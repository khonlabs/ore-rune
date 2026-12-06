//! One account's syncing, between its state machine ([`ore_core::sync`]) and the store: what each
//! step asks of the store before the account's worker can start its job, and what the worker's
//! result does to the store before the state machine hears how it went.

use ore_core::sync::{Effect, Event, State, step};
use ore_core::{
    AccountId, Call, DraftSave, MailStore, MessageId, Outcome, SaveOutcome, ServerError, StoreError, Timestamp,
};

use crate::{Answer, Done, Job, Performed, ReadBack, Reply, SaveAnswer, SaveReply};

/// One account's syncing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Syncing {
    account: AccountId,
    state: State,
}

/// What moving an account's syncing on came to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Turn {
    /// The job for the account's worker, when one starts.
    pub job: Option<Job>,
    /// The messages new to Ore that came: bodies worth fetching ahead.
    pub inserted: Vec<MessageId>,
    /// Those of them that arrived, read past where their scope had been read up to the present:
    /// what may be new mail ([`ore_core::new_mail`]).
    pub arrived: Vec<MessageId>,
    /// What the server refused, each call with why: what it changed here is undone.
    pub refused: Vec<(Call, ServerError)>,
    /// The drafts the server refused to keep, each with why: they stay here as saved.
    pub unsaved: Vec<(DraftSave, ServerError)>,
}

impl Syncing {
    /// `account`'s syncing as Ore opens, its first full pass due at `now`.
    pub fn new(account: AccountId, now: Timestamp) -> Self {
        Self { account, state: State::new(now) }
    }

    pub fn account(&self) -> AccountId {
        self.account
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    /// When it next has something to do on its own: a full pass or requests come due, a pause
    /// ends. None while only a job's result or the person moves it on.
    pub fn next_wake(&self, store: &MailStore) -> Option<Timestamp> {
        let due = if self.state.heeds_due() { store.requests_due(self.account) } else { None };
        self.state.next_tick().into_iter().chain(due).min()
    }

    /// The clock reached `now`: requests come due are handed over, a full pass come due starts, a
    /// pause ends. The job for the worker, when one starts.
    pub fn wake(&mut self, store: &mut MailStore, now: Timestamp) -> Option<Job> {
        // A job started for requests due leaves a pass under way, which a tick starts no other in.
        let job = if self.requests_due(store, now) { self.handle(store, Event::Due, now) } else { None };
        job.or_else(|| self.handle(store, Event::Tick, now))
    }

    /// Whether the store has requests due at `now` that the state machine is to hear of.
    fn requests_due(&self, store: &MailStore, now: Timestamp) -> bool {
        self.state.heeds_due() && store.requests_due(self.account).is_some_and(|due| due <= now)
    }

    /// Moves it on by `event` at `now`, doing what the step asks of the store. The job for the
    /// worker, when one starts.
    pub fn handle(&mut self, store: &mut MailStore, event: Event, now: Timestamp) -> Option<Job> {
        let mut event = event;
        loop {
            match step(&mut self.state, event, now) {
                Effect::None | Effect::Changed => return None,
                Effect::List { hurry } => {
                    if hurry {
                        store.hurry(self.account, now);
                    }
                    return Some(Job::List);
                }
                Effect::Perform => {
                    let calls = store.claim(self.account, now);
                    let saves = store.claim_saves(self.account, now);
                    if !calls.is_empty() || !saves.is_empty() {
                        return Some(Job::Perform { calls, saves });
                    }
                    // Nothing came due after all: done at once.
                    event = Event::Performed;
                }
                Effect::Sync(scope) => {
                    let state = store.sync_state(self.account, &scope);
                    return Some(Job::Sync { scope, state });
                }
            }
        }
    }

    /// Takes what the worker did into the store at `now`, then moves on: the next job, and what
    /// the store took that the app acts on.
    pub fn finished(&mut self, store: &mut MailStore, done: Done, now: Timestamp) -> Turn {
        let mut turn = Turn::default();
        let event = match done {
            Done::Listed(Ok(listing)) => match store.replace_mailboxes(self.account, listing.mailboxes) {
                Ok(()) => Event::Listed(listing.scopes),
                Err(error) => Event::Failed(not_taken(error)),
            },
            Done::Listed(Err(error)) | Done::Synced(Err(error)) => Event::Failed(error),
            Done::Synced(Ok(changes)) => {
                let more = changes.more;
                match store.apply_changes(self.account, changes) {
                    Ok(applied) => {
                        turn.inserted = applied.inserted;
                        turn.arrived = applied.arrived;
                        Event::Synced { more }
                    }
                    Err(StoreError::UnknownRemoteMailbox { .. }) => Event::Unlisted,
                    Err(error) => Event::Failed(not_taken(error)),
                }
            }
            Done::Performed(performed) => self.take_answers(store, performed, &mut turn, now),
        };
        // Requests that came due during the job go before the pass's next one: noted, they start
        // nothing yet.
        if self.requests_due(store, now) {
            step(&mut self.state, Event::Due, now);
        }
        turn.job = self.handle(store, event, now);
        turn
    }

    /// Takes the server's answers to the calls and drafts handed over: how the job went.
    fn take_answers(&self, store: &mut MailStore, performed: Performed, turn: &mut Turn, now: Timestamp) -> Event {
        let mut failure = performed.failure;
        for Answer { call, reply } in performed.answers {
            match reply {
                Reply::Done(renamed) => store.answer(&call, Outcome::Done { renamed }, now),
                Reply::Later => store.answer(&call, Outcome::Later, now),
                Reply::Refused { why, read_back } => {
                    store.answer(&call, Outcome::Refused, now);
                    if let Some(read_back) = read_back
                        && let Err(error) = self.show(store, read_back, &mut turn.inserted)
                    {
                        failure.get_or_insert(not_taken(error));
                    }
                    turn.refused.push((call, why));
                }
            }
        }
        for SaveAnswer { save, reply } in performed.saves {
            match reply {
                SaveReply::Saved(reference) => store.answer_save(&save, SaveOutcome::Saved(reference), now),
                SaveReply::Later => store.answer_save(&save, SaveOutcome::Later, now),
                SaveReply::Refused(why) => {
                    store.answer_save(&save, SaveOutcome::Refused, now);
                    turn.unsaved.push((save, why));
                }
            }
        }
        match failure {
            Some(error) => Event::Failed(error),
            None => Event::Performed,
        }
    }

    /// Shows messages read back from the server again, noting those new to Ore in `inserted`.
    fn show(
        &self,
        store: &mut MailStore,
        read_back: ReadBack,
        inserted: &mut Vec<MessageId>,
    ) -> Result<(), StoreError> {
        store.replace_mailboxes(self.account, read_back.mailboxes)?;
        for changes in read_back.changes {
            inserted.extend(store.apply_changes(self.account, changes)?.inserted);
        }
        Ok(())
    }
}

/// A server's answer the store wouldn't take, as a failure of the server's.
fn not_taken(error: StoreError) -> ServerError {
    ServerError::Garbled(format!("Ore couldn’t take what the server sent: {error}."))
}

#[cfg(test)]
mod tests;
