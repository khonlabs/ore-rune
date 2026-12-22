//! The rest of a conversation, from its account's server. Sync reads each mailbox back only so
//! far, so Ore may lack a conversation's older messages, or answers filed where sync has yet to read
//! back to. Its account's server is asked for what it has of one ([`MailStore::thread_search`]) by
//! the account's search worker ([`searching`](super::searching)), and what comes is kept as a
//! search's hits are.
//!
//! One is asked about when the person opens it, for the reader to show it whole, and when they do
//! something to it that goes on every message of it ([`Action::needs_every_message`]): archived but
//! for the messages Ore lacks, a conversation would stay in the Inbox everywhere else. What they do
//! to it before the answer comes is remembered, opening it included, which reads it, and done to
//! each message of it that comes meanwhile and was of what they had seen ([`Seen`]): with the
//! answer, or before it with older mail read back, a search or a survey. Moved back to the Inbox, a
//! conversation is as if it had never been filed, and one of it that comes in Trash or Junk went
//! there on its own: each stays where its server has it. Undo takes what was done back with the
//! rest, and forgets it while it waits.
//!
//! A conversation is asked about once while Ore is open, quietly: no one waits for it. Each server
//! is asked about one at a time, the one opened last first, then those acted on, in turn and
//! [`APART`], so however many are filed at once never come as a burst. One whose asking fails is
//! asked about again when next opened or, with something to do to what comes, once sync has reached
//! the server since ([`step`]). Conversations that mail joins into one keep each their own lookup,
//! and what is done to the one is done to what comes for any of them. An account waiting for the person to sign in again isn't asked: a
//! try wouldn't change that. Nothing of this is kept between launches.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::mem;

use ore_core::{AccountId, Action, MailIntent, MailStore, MessageId, Scope, Seen, ThreadId, Timestamp};
use ore_ui::format;
use rune::{Tx, WakeKey};

use super::Syncs;
use super::searching::Job;
use crate::App;
use crate::app::history::ChangeId;

/// How many times a server that couldn't say what it has of a conversation is asked before what was
/// done to it is let go: one that never can isn't asked for ever.
const TRIES: u32 = 3;
/// How many seconds after a server is asked about a conversation it is asked about one acted on: it
/// lets an account ask only so much of it a minute, and filing hundreds at once is not to keep new
/// mail and what the person does meanwhile waiting for it.
const APART: f64 = 5.0;
/// Wakes the window when the next conversation waiting its turn may be asked about.
const LOOKUP_DUE: WakeKey = WakeKey::new(11);

/// The conversations asked about since Ore opened, and those to be.
#[derive(Debug, Default)]
pub(super) struct Threads {
    /// The message open when conversations were last looked up: the one open is asked about once it
    /// changes.
    around: Option<MessageId>,
    /// Where asking about each stands, by its id when it was first wanted. One not here is
    /// [`Lookup::Unasked`].
    lookups: HashMap<ThreadId, Lookup>,
    /// How many turns were given out, ever.
    turns: u64,
    /// When, by the window's clock, each account's server may be asked about the next conversation
    /// acted on ([`APART`]).
    paced: HashMap<AccountId, f64>,
    /// The message that had come last when what came was last looked over
    /// ([`follow_mail`](Self::follow_mail)).
    last: MessageId,
    /// What came of conversations with something to do to it, not yet done
    /// ([`App::finish_threads`]).
    brought: Vec<Brought>,
}

/// Where asking about a conversation stands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum Lookup {
    /// It isn't asked about, nor to be.
    #[default]
    Unasked,
    /// It is asked about once its turn comes.
    Waiting(Ask, Turn),
    /// Its account's search worker is asking its server.
    Asking(Ask),
    /// Its server couldn't say, as of then: it is asked again once sync has reached it since.
    Failed(Ask, Timestamp),
    /// Its server answered: it isn't asked about again.
    Answered,
}

/// What is asked about a conversation, and what for.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Ask {
    account: AccountId,
    /// The message of it last opened or acted on, which it is found by.
    message: MessageId,
    /// What the person did to it whole, oldest first, to do to what comes.
    done: Vec<Done>,
    /// How many times its server couldn't say.
    failures: u32,
}

/// Something the person did to a conversation whole.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Done {
    /// Which of all they did or opened it was, counting up.
    turn: u64,
    action: Action,
    /// What they had seen of it then: it is done to no other message of it.
    seen: Seen,
    /// The change of theirs it is part of, for Undo to take both back. None for opening it, which
    /// reads it and is no change of theirs.
    change: Option<ChangeId>,
}

/// A conversation's place among its account's that wait, the least first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Turn {
    /// The person opened it: before any acted on, the last opened first, as that is what they read.
    Opened(Reverse<u64>),
    /// They did something to it: in the order they did.
    ActedOn(u64),
}

/// What moves asking about a conversation on.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Event {
    /// The person opened it, or did something to it.
    Wanted(Ask, Turn),
    /// Its account's search worker was handed it.
    Asked,
    /// There is nothing to ask of it after all.
    Nothing,
    Answered,
    /// Its server couldn't say, or couldn't be asked, as of then.
    Failed(Timestamp),
    /// Sync last reached its account's server then: it may take this turn, if that is since it
    /// failed.
    Reached(Timestamp, Turn),
    /// The person took this change back.
    Undone(ChangeId),
}

/// Messages of a conversation that came after what the person did to it.
#[derive(Debug)]
struct Brought {
    messages: Vec<MessageId>,
    done: Vec<Done>,
}

/// Moves `lookup` on by `event`.
fn step(lookup: &mut Lookup, event: Event) {
    *lookup = match (mem::take(lookup), event) {
        (Lookup::Unasked, Event::Wanted(ask, turn)) => Lookup::Waiting(ask, turn),
        (Lookup::Waiting(ask, turn), Event::Wanted(more, sooner)) => Lookup::Waiting(ask.and(more), turn.min(sooner)),
        (Lookup::Asking(ask), Event::Wanted(more, _)) => Lookup::Asking(ask.and(more)),
        // Opened, it is asked again at once: the person is looking at it.
        (Lookup::Failed(ask, _), Event::Wanted(more, turn @ Turn::Opened(_))) => Lookup::Waiting(ask.and(more), turn),
        (Lookup::Failed(ask, at), Event::Wanted(more, Turn::ActedOn(_))) => Lookup::Failed(ask.and(more), at),

        (Lookup::Waiting(ask, _), Event::Asked) => Lookup::Asking(ask),
        (Lookup::Waiting(..), Event::Nothing) => Lookup::Unasked,

        (_, Event::Answered) => Lookup::Answered,

        (Lookup::Waiting(ask, _) | Lookup::Asking(ask), Event::Failed(at)) => {
            let failures = ask.failures + 1;
            // With nothing to do to what comes, it can wait for the person to open it again.
            if ask.done.is_empty() || failures == TRIES {
                Lookup::Unasked
            } else {
                Lookup::Failed(Ask { failures, ..ask }, at)
            }
        }
        (Lookup::Failed(ask, at), Event::Reached(since, turn)) if since > at => Lookup::Waiting(ask, turn),

        (Lookup::Waiting(ask, turn), Event::Undone(change)) => match (ask.without(change), turn) {
            (ask, Turn::ActedOn(_)) if ask.done.is_empty() => Lookup::Unasked,
            (ask, turn) => Lookup::Waiting(ask, turn),
        },
        (Lookup::Asking(ask), Event::Undone(change)) => Lookup::Asking(ask.without(change)),
        (Lookup::Failed(ask, at), Event::Undone(change)) => match ask.without(change) {
            ask if ask.done.is_empty() => Lookup::Unasked,
            ask => Lookup::Failed(ask, at),
        },

        (unmoved, _) => unmoved,
    };
}

impl Ask {
    /// This and `more`, wanted since.
    fn and(mut self, more: Self) -> Self {
        self.message = more.message;
        self.done.extend(more.done);
        self
    }

    /// This, but for what was done as part of `change`.
    fn without(mut self, change: ChangeId) -> Self {
        self.done.retain(|done| done.change != Some(change));
        self
    }
}

impl Done {
    /// Whether nothing is left of it to do at `now`: a snooze that ended meanwhile.
    fn is_over(&self, now: Timestamp) -> bool {
        matches!(self.action, Action::Snooze { until } if until <= now)
    }

    /// What of `done`, oldest first, stands at `now`: moved back to the Inbox, a conversation is as
    /// if none of what filed it before had been done.
    fn standing(done: Vec<Self>, now: Timestamp) -> impl Iterator<Item = Self> {
        let back = done.iter().filter(|done| done.action == Action::MoveToInbox).map(|done| done.turn).max();
        done.into_iter().filter(move |done| {
            !done.is_over(now) && !(done.action.is_triage() && back.is_some_and(|b| done.turn <= b))
        })
    }
}

impl Lookup {
    /// What is asked, while it is asked or to be.
    fn ask(&self) -> Option<&Ask> {
        match self {
            Self::Waiting(ask, _) | Self::Asking(ask) | Self::Failed(ask, _) => Some(ask),
            Self::Unasked | Self::Answered => None,
        }
    }

    /// What the person did to the conversation, to do to what comes of it.
    fn done(&self) -> &[Done] {
        self.ask().map_or(&[], |ask| &ask.done)
    }
}

impl Threads {
    /// `open`, the message open now, once each time it changes: none while it stays the same, or
    /// no message is open.
    fn moved(&mut self, open: Option<MessageId>) -> Option<MessageId> {
        if self.around == open {
            return None;
        }
        self.around = open;
        open
    }

    /// Moves asking about conversation `thread` on by `event`, as [`step`] does.
    fn step(&mut self, thread: ThreadId, event: Event) {
        let mut lookup = self.lookups.remove(&thread).unwrap_or_default();
        step(&mut lookup, event);
        if lookup != Lookup::Unasked {
            self.lookups.insert(thread, lookup);
        }
    }

    /// The person opened the conversations of `messages` or acted on them, as `turn` says, and what
    /// they `did` to each whole, when, as which change. One not asked about yet is to be, where
    /// `store` says its server may have more of it, unless what was done goes on the messages here
    /// alone.
    fn want(
        &mut self,
        store: &MailStore,
        messages: &[MessageId],
        turn: fn(u64) -> Turn,
        did: Option<(&Action, Timestamp, Option<ChangeId>)>,
    ) {
        // What came before this has it done already.
        self.follow_mail(store);
        let older: HashSet<AccountId> = store.older_mail(Scope::AllMail).into_iter().map(|(of, _)| of).collect();
        let starts = did.is_none_or(|(action, ..)| action.needs_every_message());
        let mut lookups = self.by_conversation(store);
        for message in messages.iter().filter_map(|id| store.message(*id)) {
            // Taken out as it is met: each conversation once.
            let keys = lookups.insert(message.thread, Vec::new());
            let keys = keys.unwrap_or_else(|| {
                let starts = starts && older.contains(&message.account);
                starts.then_some(message.thread).into_iter().collect()
            });
            if keys.is_empty() {
                continue;
            }
            self.turns += 1;
            let done = did.map(|(action, at, change)| {
                let seen = store.seen_of(message.thread, at);
                Done { turn: self.turns, action: action.clone(), seen, change }
            });
            let ask =
                Ask { account: message.account, message: message.id, done: done.into_iter().collect(), failures: 0 };
            for key in keys {
                self.step(key, Event::Wanted(ask.clone(), turn(self.turns)));
            }
        }
    }

    /// The message that conversation `thread`, asked about or to be, is found by now: the one last
    /// opened or acted on, or, that one gone, another of it that is here still, under another name
    /// maybe where its server named it anew as it moved it.
    fn found_by(&self, store: &MailStore, thread: ThreadId) -> Option<MessageId> {
        let ask = self.lookups.get(&thread)?.ask()?;
        let held = || ask.done.iter().flat_map(|done| &done.seen.held);
        store
            .message(ask.message)
            .map(|message| message.id)
            .or_else(|| store.thread_members(thread).first().copied())
            .or_else(|| held().find_map(|id| store.identified(ask.account, id).next()).map(|message| message.id))
    }

    /// The lookups there are of each conversation as it stands in `store`: several where mail that
    /// came since has joined those they are of into one.
    fn by_conversation(&self, store: &MailStore) -> HashMap<ThreadId, Vec<ThreadId>> {
        let mut lookups: HashMap<ThreadId, Vec<ThreadId>> = HashMap::new();
        for &key in self.lookups.keys() {
            let message = self.found_by(store, key).and_then(|message| store.message(message));
            lookups.entry(message.map_or(key, |message| message.thread)).or_default().push(key);
        }
        lookups
    }

    /// What is asked about `account`'s conversations, or to be: each with where that stands.
    fn of(&self, account: AccountId) -> impl Iterator<Item = (ThreadId, &Lookup)> {
        let of_account = move |lookup: &Lookup| lookup.ask().is_some_and(|ask| ask.account == account);
        self.lookups.iter().filter(move |(_, lookup)| of_account(lookup)).map(|(&thread, lookup)| (thread, lookup))
    }

    /// The conversation of `account` to ask about at `now`, and the message it is found by: none
    /// while what is first in turn has yet to wait ([`due`](Self::due)).
    fn next(&self, account: AccountId, now: f64) -> Option<(ThreadId, MessageId)> {
        let due = self.due(account).is_none_or(|due| due <= now);
        self.first(account).filter(|_| due).map(|(_, thread, message)| (thread, message))
    }

    /// When the conversation of `account` first in turn may be asked about: none where none is, or
    /// it may be at once, as one the person opened.
    fn due(&self, account: AccountId) -> Option<f64> {
        let (turn, ..) = self.first(account)?;
        self.paced.get(&account).copied().filter(|_| matches!(turn, Turn::ActedOn(_)))
    }

    /// The conversation of `account` first in turn, and the message it is found by: none while one is
    /// being asked about, or, but for one the person opened, until sync has reached the server since
    /// it couldn't say.
    fn first(&self, account: AccountId) -> Option<(Turn, ThreadId, MessageId)> {
        if self.of(account).any(|(_, lookup)| matches!(lookup, Lookup::Asking(_))) {
            return None;
        }
        let waiting = self.of(account).filter_map(|(thread, lookup)| match lookup {
            Lookup::Waiting(ask, turn) => Some((*turn, thread, ask.message)),
            _ => None,
        });
        let (turn, thread, message) = waiting.min_by_key(|(turn, ..)| *turn)?;
        let failed = self.of(account).any(|(_, lookup)| matches!(lookup, Lookup::Failed(..)));
        (!failed || matches!(turn, Turn::Opened(_))).then_some((turn, thread, message))
    }

    /// Sync last reached `account`'s server `at` then: what failed before is asked about again, in
    /// the order it failed.
    fn reached(&mut self, account: AccountId, at: Timestamp) {
        let failed = self.of(account).filter_map(|(thread, lookup)| match lookup {
            Lookup::Failed(_, since) => Some((*since, thread)),
            _ => None,
        });
        let mut failed: Vec<(Timestamp, ThreadId)> = failed.collect();
        failed.sort_unstable();
        for (_, thread) in failed {
            self.turns += 1;
            self.step(thread, Event::Reached(at, Turn::ActedOn(self.turns)));
        }
    }

    /// Notes the messages that came to `store` since the last look, whatever brought them, of the
    /// conversations the person did something to: it is to be done to them too, but for one that
    /// comes in Trash or Junk, which went there on its own.
    fn follow_mail(&mut self, store: &MailStore) {
        let last = mem::replace(&mut self.last, store.last_in());
        if last == self.last || self.lookups.values().all(|lookup| lookup.done().is_empty()) {
            return;
        }
        let mut came: HashMap<ThreadId, Vec<MessageId>> = HashMap::new();
        for message in store.came_after(last).filter(|message| !store.is_discarded(message)) {
            came.entry(message.thread).or_default().push(message.id);
        }
        for (thread, keys) in self.by_conversation(store) {
            let Some(messages) = came.remove(&thread) else { continue };
            let of_each = keys.iter().filter_map(|key| self.lookups.get(key)).flat_map(Lookup::done);
            let mut done: Vec<Done> = of_each.cloned().collect();
            done.sort_by_key(|done| done.turn);
            done.dedup_by_key(|done| done.turn);
            if !done.is_empty() {
                self.brought.push(Brought { messages, done });
            }
        }
    }

    /// Conversation `thread`, found by `message`, was asked about: what its server has of it is in
    /// `store`, unless it couldn't say, and then maybe some of it. It isn't asked about again, nor is
    /// the one `message` is in now, which the mail that came may have joined it to, unless that is
    /// still to be on its own.
    pub(super) fn answered(&mut self, store: &MailStore, thread: ThreadId, message: MessageId, said: bool) {
        // While what the person did to it is known.
        self.follow_mail(store);
        if !said {
            self.step(thread, Event::Failed(format::now()));
            return;
        }
        self.step(thread, Event::Answered);
        if let Some(joined) = store.message(message).map(|message| message.thread) {
            self.lookups.entry(joined).or_insert(Lookup::Answered);
        }
    }

    /// `account`'s search worker stopped: its server couldn't say what it was being asked.
    pub(super) fn stopped(&mut self, account: AccountId) {
        let asked = self.of(account).find(|(_, lookup)| matches!(lookup, Lookup::Asking(_)));
        if let Some((thread, _)) = asked {
            self.step(thread, Event::Failed(format::now()));
        }
    }

    /// Forgets what the accounts that aren't `kept` were to be asked about.
    pub(super) fn follow(&mut self, kept: impl Fn(&AccountId) -> bool) {
        self.lookups.retain(|_, lookup| lookup.ask().is_none_or(|ask| kept(&ask.account)));
        self.paced.retain(|account, _| kept(account));
    }
}

impl Syncs {
    /// When the next conversation waiting for its turn may be asked about, of an account whose server
    /// is asked at all.
    fn next_lookup(&self) -> Option<f64> {
        let asked = self.lines.iter().filter(|(_, line)| line.syncing.state().waits_for_sign_in().is_none());
        asked.filter_map(|(&account, _)| self.threads.due(account)).min_by(f64::total_cmp)
    }

    /// Has the conversation of `open` asked about, once each time the message open changes, then
    /// asks each account's server about its next, one at a time. Nothing is asked of an account Ore
    /// doesn't keep in step with its server, or one waiting for the person to sign in again. `now` is
    /// the window's clock.
    fn look_up_threads(&mut self, store: &MailStore, open: Option<MessageId>, now: f64) {
        if let Some(message) = self.threads.moved(open) {
            self.threads.want(store, &[message], opened, None);
        }
        let states = self.lines.iter().map(|(&account, line)| (account, line.syncing.state()));
        let reached = states.filter(|(_, state)| state.waits_for_sign_in().is_none());
        for (account, synced) in reached.map(|(account, state)| (account, state.synced_at())).collect::<Vec<_>>() {
            if let Some(at) = synced {
                self.threads.reached(account, at);
            }
            while let Some((thread, message)) = self.threads.next(account, now) {
                let message = self.threads.found_by(store, thread).unwrap_or(message);
                // Made as its turn comes: it says all that Ore holds of the account.
                let event = match store.thread_search(message) {
                    Some((_, _, search)) => match self.hand(store, account, Job::Thread { thread, message, search }) {
                        Ok(()) => {
                            self.threads.paced.insert(account, now + APART);
                            Event::Asked
                        }
                        Err(_) => Event::Failed(format::now()),
                    },
                    None => Event::Nothing,
                };
                self.threads.step(thread, event);
            }
        }
    }
}

/// The turn of a conversation opened after `turns` others were wanted.
fn opened(turns: u64) -> Turn {
    Turn::Opened(Reverse(turns))
}

impl App {
    /// Asks the servers for the rest of the conversation open, once each time the message open
    /// changes, and of those acted on, each in its turn; what comes is kept as it comes. `now` is the
    /// window's clock, which wakes it for the next turn.
    pub(crate) fn look_up_threads(&mut self, now: f64, tx: &mut Tx) {
        self.syncs.look_up_threads(&self.store, self.selection.open(), now);
        match self.syncs.next_lookup() {
            Some(due) => tx.wake_at_key(LOOKUP_DUE, due),
            None => tx.cancel_wake(LOOKUP_DUE),
        }
    }

    /// The person opened the conversation of `message`, reading it whole at `at`: what its server
    /// has of it that Ore lacks is read too, once it comes.
    pub(crate) fn thread_read(&mut self, message: MessageId, at: Timestamp) {
        self.syncs.threads.want(&self.store, &[message], opened, Some((&Action::MarkRead(true), at, None)));
    }

    /// The person did `action` at `at`, as `change`, to the conversations of `messages` whole: what
    /// their servers have of them that Ore lacks goes the same way once it comes, asked for where it
    /// wasn't.
    pub(crate) fn threads_changed(&mut self, action: &Action, messages: &[MessageId], at: Timestamp, change: ChangeId) {
        self.syncs.threads.want(&self.store, messages, Turn::ActedOn, Some((action, at, Some(change))));
    }

    /// The person took `change` back: it isn't done to what is still to come.
    pub(crate) fn threads_unchanged(&mut self, change: ChangeId) {
        let threads = &mut self.syncs.threads;
        for thread in threads.lookups.keys().copied().collect::<Vec<_>>() {
            threads.step(thread, Event::Undone(change));
        }
    }

    /// Does to what came of the conversations asked about, or to be, what the person did to each
    /// before it came, as part of the same change, so Undo takes both back. Whether that changed any.
    pub(crate) fn finish_threads(&mut self) -> bool {
        self.syncs.threads.follow_mail(&self.store);
        let now = format::now();
        let mut changed = false;
        for Brought { messages, done } in mem::take(&mut self.syncs.threads.brought) {
            for Done { action, seen, change, .. } in Done::standing(done, now) {
                let reached = self.store.reach_brought(&action, &messages, &seen);
                // It fails only where the mailbox it goes to is gone since, and then stays as it came.
                let Ok(undo) = self.store.apply(&MailIntent::new(action, reached), now) else { continue };
                changed |= !undo.is_empty();
                if let Some(change) = change {
                    self.history.join(change, undo);
                }
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests;
