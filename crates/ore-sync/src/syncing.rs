//! One account's syncing, between its state machine ([`ore_core::sync`]) and the store: what each
//! step asks of the store before the account's worker can start its job, and what the worker's
//! result does to the store before the state machine hears how it went. It keeps how each of the
//! person's asks for older mail stands, until the mail is read or the ask fails, and what came until
//! it is to be told of: a burst is read a batch at a time, and told of as one.

use std::collections::BTreeMap;
use std::mem;

use ore_core::new_mail::is_recent;
use ore_core::sync::{Effect, Event, State, step};
use ore_core::{
    AccountId, Call, ChangeSet, DraftSave, MailStore, MessageId, Outcome, Reading, RemoteMailbox, Rest, SaveOutcome,
    SenderAlias, ServerError, StoreError, SyncScope, Timestamp, Upload, Work,
};

use crate::{Answer, Done, DoubtAnswer, DoubtReply, Job, Performed, ReadBack, Reply, Reread, SaveAnswer, SaveReply};

/// One account's syncing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Syncing {
    account: AccountId,
    state: State,
    /// The person's asks for older mail, by scope: each until it is read, or once it failed until
    /// they ask again.
    older: BTreeMap<SyncScope, Older>,
    /// What came and is yet to be told of.
    came: Came,
    /// Whether the job under way hands the server what the person did or wrote.
    handing_over: bool,
}

/// What came with a pass, by what the app does of it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Came {
    inserted: Vec<MessageId>,
    arrived: Vec<MessageId>,
}

/// How the person's ask for older mail in one scope stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Older {
    /// Being read back, now or later in the pass under way.
    Loading,
    /// It couldn't be read, for this reason.
    Failed(ServerError),
}

/// What moving an account's syncing on came to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Turn {
    /// The job for the account's worker, when one starts.
    pub job: Option<Job>,
    /// The messages new to Ore that came reading on: bodies worth fetching ahead. Older mail read
    /// back isn't. What came in a pass its server ended short waits for one it doesn't, as it would
    /// give none of it now either.
    pub inserted: Vec<MessageId>,
    /// The messages that arrived since their scope was first read up to the present: what may be new
    /// mail ([`ore_core::new_mail`]). What came together is here together, however many jobs it took
    /// to read.
    pub arrived: Vec<MessageId>,
    /// What the server refused, each call with why: what it changed here is undone.
    pub refused: Vec<(Call, ServerError)>,
    /// The drafts the server refused to keep, each with why: they wait in the Outbox, here as
    /// saved, until the person opens or discards them.
    pub unsaved: Vec<(DraftSave, ServerError)>,
}

impl Syncing {
    /// `account`'s syncing as Ore opens, its first full pass due at `now`.
    pub fn new(account: AccountId, now: Timestamp) -> Self {
        let (state, older, came) = (State::new(now), BTreeMap::new(), Came::default());
        Self { account, state, older, came, handing_over: false }
    }

    /// `account`'s syncing as another worker takes the place of one that stopped, its full pass due
    /// at `now` ([`State::restarted`]).
    pub fn restarted(account: AccountId, now: Timestamp) -> Self {
        Self { state: State::restarted(now), ..Self::new(account, now) }
    }

    pub fn account(&self) -> AccountId {
        self.account
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    /// Whether the server is being asked to take what the person did or wrote: what came of it isn't
    /// known here yet, and may be for a message gone since. Asked for mail in doubt again, it isn't:
    /// that can wait for another time.
    pub fn is_handing_over(&self) -> bool {
        self.handing_over
    }

    /// How the person's last ask for older mail in `scope` stands: none once it was read.
    pub fn older(&self, scope: &SyncScope) -> Option<&Older> {
        self.older.get(scope)
    }

    /// The person asked for mail in `scope` older than the store holds of it, at `now`: a batch of
    /// it is read next. While syncing is paused or waits for the person to sign in, none can be,
    /// and the ask fails at once for that reason. The job for the worker, when one starts.
    pub fn load_older(&mut self, store: &mut MailStore, scope: SyncScope, now: Timestamp) -> Option<Job> {
        self.older.insert(scope.clone(), Older::Loading);
        let job = self.handle(store, Event::Older(scope), now);
        self.settle_older(None);
        job
    }

    /// [`load_older`](Self::load_older), the person asking again after it failed: a pause, or the
    /// wait for them to sign in, ends first, as when they ask for mail.
    pub fn retry_older(&mut self, store: &mut MailStore, scope: SyncScope, now: Timestamp) -> Option<Job> {
        let refreshed = match self.state {
            State::Paused { .. } | State::SignedOut => self.handle(store, Event::Refresh, now),
            State::Resting { .. } | State::Working(_) => None,
        };
        let job = self.load_older(store, scope, now);
        refreshed.or(job)
    }

    /// Forgets the asks for older mail that failed, as the person turns to other mail: theirs to
    /// ask afresh.
    pub fn forget_failed_older(&mut self) {
        self.older.retain(|_, older| *older == Older::Loading);
    }

    /// Settles each ask for older mail the state machine no longer reads back: read, or failed for
    /// `failure` when the step that ended it failed, or for what stopped the account.
    fn settle_older(&mut self, failure: Option<&ServerError>) {
        let stopped = match &self.state {
            State::Paused { error, .. } => Some(error.clone()),
            State::SignedOut => Some(ServerError::NoCredentials),
            State::Resting { .. } | State::Working(_) => None,
        };
        let why = failure.cloned().or(stopped);
        let state = &self.state;
        self.older.retain(|scope, older| match (&*older, &why) {
            (Older::Failed(_), _) => true,
            (Older::Loading, _) if state.loads_older(scope) => true,
            (Older::Loading, Some(why)) => {
                *older = Older::Failed(why.clone());
                true
            }
            (Older::Loading, None) => false,
        });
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
                    self.handing_over = !calls.is_empty() || !saves.is_empty();
                    if self.handing_over {
                        // What the person did is answered before anything in doubt is asked for,
                        // which comes due again at once.
                        return Some(Job::Perform { calls, saves });
                    }
                    let doubtful = store.claim_doubtful(self.account, now);
                    if !doubtful.is_empty() {
                        return Some(Job::Reread(doubtful));
                    }
                    // Nothing came due after all: done at once.
                    event = Event::Performed;
                }
                Effect::Sync(scope) => {
                    let state = store.read_on(self.account, &scope, now);
                    return Some(Job::Sync { scope, state });
                }
                Effect::Older(scope) => {
                    let state = store.sync_state(self.account, &scope);
                    return Some(Job::Older { scope, state });
                }
            }
        }
    }

    /// Takes what the worker did into the store at `now`, then moves on: the next job, and what
    /// the store took that the app acts on. A full pass getting to its end after the
    /// server was out of reach, the account's mail waiting to be tried again is due at once.
    pub fn finished(&mut self, store: &mut MailStore, done: Done, now: Timestamp) -> Turn {
        let mut turn = Turn::default();
        let mut more_may_come = true;
        let handed_over = mem::take(&mut self.handing_over);
        let event = match done {
            Done::Listed(Ok(listing)) => match self.take_listing(store, listing.mailboxes, listing.senders, now) {
                Ok(()) => Event::Listed(listing.scopes),
                Err(error) => Event::Failed(not_taken(error)),
            },
            Done::Listed(Err(error)) | Done::Synced(Err(error)) => Event::Failed(error),
            Done::Synced(Ok(changes)) => {
                let (scope, reading) = (changes.scope.clone(), changes.reading);
                let rest = changes.rest(now);
                match self.take(store, changes, now) {
                    Ok(()) => {
                        if reading == (Reading::On { more: false }) {
                            store.settle_strays(self.account, &scope, now);
                        }
                        more_may_come = rest == Rest::New;
                        Event::Synced { rest }
                    }
                    Err(StoreError::UnknownRemoteMailbox { .. }) => Event::Unlisted,
                    Err(error) => Event::Failed(not_taken(error)),
                }
            }
            Done::Performed(performed) => self.take_answers(store, performed, &mut turn, now),
            Done::Reread(reread) => self.take_reread(store, reread, now),
        };
        let failure = match &event {
            Event::Failed(error) => Some(error.clone()),
            Event::Unlisted => Some(ServerError::unlisted()),
            _ => None,
        };
        // Requests that came due during the job go before the pass's next one: noted, they start
        // nothing yet. More of them than are handed over at once take turns with what the pass has to
        // read.
        if !handed_over && self.requests_due(store, now) {
            step(&mut self.state, Event::Due, now);
        }
        let lost = self.state.lost_server();
        turn.job = self.handle(store, event, now);
        if turn.job.is_none() && self.requests_due(store, now) {
            turn.job = self.handle(store, Event::Due, now);
        }
        if lost && !self.state.lost_server() {
            store.hurry_outbox(self.account, now);
        }
        self.settle_older(failure.as_ref());
        Came { inserted: turn.inserted, arrived: turn.arrived } = self.tell(store, more_may_come, now);
        turn
    }

    /// What came and is to be told of at `now`: all of it, once the pass has ended, and what arrived
    /// even where its server ended it short.
    /// While older mail is still being read, or other scopes are, new mail doesn't wait for them:
    /// only for what `more_may_come` of its own burst.
    fn tell(&mut self, store: &MailStore, more_may_come: bool, now: Timestamp) -> Came {
        let is_new = |id: &MessageId| store.message(*id).is_some_and(|message| is_recent(message.received, now));
        match self.state {
            State::Working(_) if more_may_come || !self.came.arrived.iter().any(is_new) => Came::default(),
            State::Working(_) | State::Resting { .. } => mem::take(&mut self.came),
            State::Paused { .. } | State::SignedOut => {
                Came { arrived: mem::take(&mut self.came.arrived), ..Came::default() }
            }
        }
    }

    /// Takes the server's answers to the calls and drafts handed over: how the job went.
    fn take_answers(&mut self, store: &mut MailStore, performed: Performed, turn: &mut Turn, now: Timestamp) -> Event {
        let mut failure = performed.failure;
        for Answer { call, reply } in performed.answers {
            let mut read = None;
            match reply {
                Reply::Done(renamed) => store.answer(&call, Outcome::Done { renamed }, now),
                Reply::Gone => store.answer(&call, Outcome::Gone, now),
                Reply::Later => store.answer(&call, Outcome::Later, now),
                Reply::Elsewhere { read_back } => {
                    store.answer(&call, Outcome::Elsewhere, now);
                    read = read_back;
                }
                Reply::Refused { why, read_back } => {
                    store.answer(&call, Outcome::Refused, now);
                    // Letting go of a draft's copy is nothing the person asked for: it shows again.
                    if !matches!(call.work, Work::LetGo(_)) {
                        turn.refused.push((call, why));
                    }
                    read = read_back;
                }
            }
            if let Some(read_back) = read
                && let Err(error) = self.show(store, read_back, now)
            {
                failure.get_or_insert(not_taken(error));
            }
        }
        for SaveAnswer { save, reply } in performed.saves {
            match reply {
                SaveReply::Saved(copy) => store.answer_save(&save, SaveOutcome::Saved(copy), now),
                SaveReply::Later => store.answer_save(&save, SaveOutcome::Later, now),
                SaveReply::Refused(why) => {
                    store.answer_save(&save, SaveOutcome::Refused(why.to_string()), now);
                    // Saved again since it went up, that save goes next: nothing to tell yet.
                    if matches!(store.upload(save.message), Some(Upload::Refused { .. })) {
                        turn.unsaved.push((save, why));
                    }
                }
            }
        }
        performed_or(failure)
    }

    /// Takes what the server says of the messages in doubt: how the job went.
    fn take_reread(&mut self, store: &mut MailStore, reread: Reread, now: Timestamp) -> Event {
        for DoubtAnswer { references, reply } in reread.answers {
            let outcome = match reply {
                DoubtReply::Read(read_back) => match self.show(store, read_back, now) {
                    Ok(()) => Outcome::Done { renamed: Vec::new() },
                    // Filed in a mailbox made since the mailboxes were listed, moments before.
                    Err(_) => Outcome::Later,
                },
                DoubtReply::Later => Outcome::Later,
                DoubtReply::Refused => Outcome::Refused,
            };
            store.answer_doubtful(self.account, &references, &outcome, now);
        }
        performed_or(reread.failure)
    }

    /// Takes the `mailboxes` the server lists into the store at `now`, and the `senders`, when it says.
    fn take_listing(
        &self,
        store: &mut MailStore,
        mailboxes: Vec<RemoteMailbox>,
        senders: Option<Vec<SenderAlias>>,
        now: Timestamp,
    ) -> Result<(), StoreError> {
        store.replace_mailboxes(self.account, mailboxes)?;
        store.doubt_unfiled(self.account, now);
        senders.map_or(Ok(()), |senders| store.list_senders(self.account, senders))
    }

    /// Shows messages read again from the server as it now has them, in the mailboxes it now lists.
    fn show(&mut self, store: &mut MailStore, read_back: ReadBack, now: Timestamp) -> Result<(), StoreError> {
        self.take_listing(store, read_back.mailboxes, None, now)?;
        read_back.changes.into_iter().try_for_each(|changes| self.take(store, changes, now))
    }

    /// Takes `changes` into the store at `now`, the one way in for all the server says of its mail,
    /// whatever it was asked: what comes to a muted conversation is kept out of the Inbox, the
    /// person's filters run on what arrived, an answer brings its snoozed conversation back, and
    /// what is new is kept to be told of.
    fn take(&mut self, store: &mut MailStore, changes: ChangeSet, now: Timestamp) -> Result<(), StoreError> {
        let reads_back = changes.reading == Reading::Back;
        let applied = store.apply_changes(self.account, changes)?;
        let applied = store.keep_muted_out(applied, now);
        let arrived = applied.arrived.clone();
        let applied = store.apply_filters(applied, now);
        // Read by a filter, it came all the same.
        store.wake_answered(&arrived, now);
        if !reads_back {
            self.came.inserted.extend(applied.inserted);
        }
        self.came.arrived.extend(applied.arrived);
        Ok(())
    }
}

/// How a job that asked the server something went: done, or stopped short by `failure`.
fn performed_or(failure: Option<ServerError>) -> Event {
    failure.map_or(Event::Performed, Event::Failed)
}

/// A server's answer the store wouldn't take, as a failure of the server's.
fn not_taken(error: StoreError) -> ServerError {
    ServerError::Garbled(format!("Ore couldn’t take what the server sent: {error}."))
}

#[cfg(test)]
mod tests;
