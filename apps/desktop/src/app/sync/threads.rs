//! The rest of a conversation, from its account's server. Sync reads each mailbox back only so
//! far, so Ore may lack a conversation's older messages, or answers filed where sync has yet to read
//! back to. Its account's server is asked for what it has of one ([`MailStore::thread_search`]) by
//! the account's search worker ([`searching`](super::searching)), and what comes is kept as a
//! search's hits are.
//!
//! One is asked about when the person opens it, for the reader to show it whole, and when they do
//! something to it that goes on every message of it ([`Action::needs_every_message`]): archived but
//! for the messages Ore lacks, a conversation would stay in the Inbox everywhere else. What they do
//! to it before the answer comes, opening it included, which reads it, the store keeps as a
//! [`Deed`](ore_core::Deed), and it is done to each message of it that comes meanwhile and was of
//! what they had seen: with the answer, or before it with older mail read back, a search or a
//! survey. Undo takes what was done back with the rest, and forgets it while it waits.
//!
//! A conversation is asked about once while Ore is open, quietly: no one waits for it. Each server
//! is asked about one at a time, the one opened last first, then those acted on, in turn and
//! [`APART`], so however many are filed at once never come as a burst. One whose asking fails is
//! asked about again when next opened or, with something to do to what comes, once sync has reached
//! the server since and it has waited longer with each failure ([`retry`], [`step`]), for as long as
//! it takes. Conversations that mail joins into one keep each their own lookup, and what is done to
//! the one is done to what comes for any of them. An account waiting for the person to sign in again
//! isn't asked: a try wouldn't change that.
//!
//! What is done to a conversation is over once its server has answered, there is nothing to ask it
//! or the person takes it back. What isn't over as Ore closes was saved with the mail, and its
//! conversation is asked about once Ore opens again ([`Threads::resume`]); nothing else of this is
//! kept between launches.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::mem;

use ore_core::{AccountId, Action, DeedId, MailStore, MessageId, Scope, ThreadId, Timestamp, Undo, retry};
use ore_sync::Kept;
use ore_ui::format;

use super::searching::Job;
use super::{Syncs, reached_since};
use crate::App;
use crate::app::history::ChangeId;

/// How many seconds after a server is asked about a conversation it is asked about one acted on: it
/// lets an account ask only so much of it a minute, and filing hundreds at once is not to keep new
/// mail and what the person does meanwhile waiting for it.
const APART: f64 = 5.0;

/// The conversations asked about since Ore opened, and those to be.
#[derive(Debug, Default)]
pub(super) struct Threads {
    /// The message open when conversations were last looked up: the one open is asked about once it
    /// changes.
    around: Option<MessageId>,
    /// Where asking about each stands, by its id when it was first wanted. One not here is
    /// [`Lookup::Unasked`].
    lookups: HashMap<ThreadId, Lookup>,
    /// Those of `lookups` under way, by the account whose server is asked: however many wait, each look
    /// at what is due finds it at once.
    queues: BTreeMap<AccountId, Queue>,
    /// How many turns were given out, ever.
    turns: u64,
    /// The message that had come last when what came was last looked over
    /// ([`follow_mail`](Self::follow_mail)).
    last: MessageId,
    /// The change of the person's each thing done to a conversation is part of, for Undo to take both
    /// back: none for opening it, which reads it and is no change of theirs, nor for what an earlier
    /// run left.
    changes: HashMap<DeedId, ChangeId>,
    /// What was done to the messages that came, for the change it is part of to take back too
    /// ([`App::finish_threads`]).
    done: Vec<(Option<ChangeId>, Undo)>,
    /// What was done to a conversation of which nothing more is to come: over, for the store to forget,
    /// where nothing is of any other it was done to ([`take_over`](Self::take_over)).
    let_go: BTreeSet<DeedId>,
}

/// What one account's server is asked about, and is to be.
#[derive(Debug, Default)]
struct Queue {
    /// The conversation it is being asked about: one at a time.
    asking: Option<ThreadId>,
    /// Those that wait, the first in turn first.
    waiting: BTreeSet<(Turn, ThreadId)>,
    /// Those it couldn't say of, the first that may be asked about again first.
    failed: BTreeSet<(Timestamp, ThreadId)>,
    /// When, by the window's clock, it may be asked about the next one acted on ([`APART`]).
    paced: Option<f64>,
    /// When it last couldn't say, or be asked, until sync has reached it since.
    unreached: Option<Timestamp>,
}

impl Queue {
    /// Puts conversation `thread` where asking about it stands.
    fn insert(&mut self, thread: ThreadId, lookup: &Lookup) {
        match lookup {
            Lookup::Waiting(_, turn) => _ = self.waiting.insert((*turn, thread)),
            Lookup::Asking(_) => self.asking = Some(thread),
            Lookup::Failed(_, until) => _ = self.failed.insert((*until, thread)),
            Lookup::Unasked | Lookup::Answered => {}
        }
    }

    /// Takes conversation `thread`, whose asking stands so, out again.
    fn remove(&mut self, thread: ThreadId, lookup: &Lookup) {
        match lookup {
            Lookup::Waiting(_, turn) => _ = self.waiting.remove(&(*turn, thread)),
            Lookup::Asking(_) => self.asking = None,
            Lookup::Failed(_, until) => _ = self.failed.remove(&(*until, thread)),
            Lookup::Unasked | Lookup::Answered => {}
        }
    }

    /// The conversation first in turn, and its turn: none while one is being asked about, or, but for
    /// one the person opened, until sync has reached the server since it couldn't say of any.
    fn first(&self) -> Option<(Turn, ThreadId)> {
        let &(turn, thread) = self.waiting.first().filter(|_| self.asking.is_none())?;
        (self.unreached.is_none() || matches!(turn, Turn::Opened(_))).then_some((turn, thread))
    }

    /// When the conversation first in turn may be asked about: none where none is, or it may be at once,
    /// as one the person opened.
    fn due(&self) -> Option<f64> {
        let (turn, _) = self.first()?;
        self.paced.filter(|_| matches!(turn, Turn::ActedOn(_)))
    }

    /// When the first conversation that failed before may be asked about again: none until sync has
    /// reached the server since, which says so.
    fn due_again(&self) -> Option<Timestamp> {
        self.failed.first().filter(|_| self.unreached.is_none()).map(|&(until, _)| until)
    }

    fn threads(&self) -> impl Iterator<Item = ThreadId> {
        let waiting = self.waiting.iter().map(|&(_, thread)| thread);
        self.asking.into_iter().chain(waiting).chain(self.failed.iter().map(|&(_, thread)| thread))
    }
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
    /// Its server couldn't say: it may be asked again from then on, once sync has reached it since.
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
    /// What the person did to it whole, to do to what comes.
    deeds: Vec<DeedId>,
    /// How many times its server couldn't say.
    failures: u32,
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
    /// Sync has reached its account's server since that couldn't say, and it is this late: it may
    /// take this turn, if it has waited long enough.
    Reached(Timestamp, Turn),
    /// This, done to it, isn't to be done to what comes of it: taken back, or done again since.
    Forgotten(DeedId),
    /// Its account was removed.
    Gone,
}

/// Moves `lookup` on by `event`.
fn step(lookup: &mut Lookup, event: Event) {
    *lookup = match (mem::take(lookup), event) {
        (Lookup::Unasked, Event::Wanted(ask, turn)) => Lookup::Waiting(ask, turn),
        (Lookup::Waiting(ask, turn), Event::Wanted(more, sooner)) => Lookup::Waiting(ask.and(more), turn.min(sooner)),
        (Lookup::Asking(ask), Event::Wanted(more, _)) => Lookup::Asking(ask.and(more)),
        // Opened, it is asked again at once: the person is looking at it.
        (Lookup::Failed(ask, _), Event::Wanted(more, turn @ Turn::Opened(_))) => Lookup::Waiting(ask.and(more), turn),
        (Lookup::Failed(ask, until), Event::Wanted(more, Turn::ActedOn(_))) => Lookup::Failed(ask.and(more), until),

        (Lookup::Waiting(ask, _), Event::Asked) => Lookup::Asking(ask),
        (Lookup::Waiting(..), Event::Nothing) => Lookup::Unasked,

        (_, Event::Answered) => Lookup::Answered,

        // With nothing to do to what comes, it can wait for the person to open it again.
        (Lookup::Waiting(ask, _) | Lookup::Asking(ask), Event::Failed(_)) if ask.deeds.is_empty() => Lookup::Unasked,
        (Lookup::Waiting(ask, _) | Lookup::Asking(ask), Event::Failed(at)) => {
            let failures = ask.failures + 1;
            Lookup::Failed(Ask { failures, ..ask }, at + retry::wait_after(failures))
        }
        // With longer to go than it was to wait at all, the clock was set back since.
        (Lookup::Failed(ask, until), Event::Reached(now, turn))
            if until <= now || until > now + retry::wait_after(ask.failures) =>
        {
            Lookup::Waiting(ask, turn)
        }

        (Lookup::Waiting(ask, turn), Event::Forgotten(deed)) => match (ask.without(deed), turn) {
            (ask, Turn::ActedOn(_)) if ask.deeds.is_empty() => Lookup::Unasked,
            (ask, turn) => Lookup::Waiting(ask, turn),
        },
        (Lookup::Asking(ask), Event::Forgotten(deed)) => Lookup::Asking(ask.without(deed)),
        (Lookup::Failed(ask, until), Event::Forgotten(deed)) => match ask.without(deed) {
            ask if ask.deeds.is_empty() => Lookup::Unasked,
            ask => Lookup::Failed(ask, until),
        },

        (_, Event::Gone) => Lookup::Unasked,

        (unmoved, _) => unmoved,
    };
}

impl Ask {
    /// This and `more`, wanted since.
    fn and(mut self, more: Self) -> Self {
        self.message = more.message;
        self.deeds.extend(more.deeds);
        self
    }

    /// This, but for `deed`.
    fn without(mut self, deed: DeedId) -> Self {
        self.deeds.retain(|done| *done != deed);
        self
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
    fn deeds(&self) -> &[DeedId] {
        self.ask().map_or(&[], |ask| &ask.deeds)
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
        if let Some(ask) = lookup.ask() {
            self.queue(ask.account).remove(thread, &lookup);
        }
        let did = lookup.deeds().to_vec();
        step(&mut lookup, event);
        self.let_go.extend(did.into_iter().filter(|deed| !lookup.deeds().contains(deed)));
        if let Some(ask) = lookup.ask() {
            self.queue(ask.account).insert(thread, &lookup);
        }
        if lookup != Lookup::Unasked {
            self.lookups.insert(thread, lookup);
        }
    }

    fn queue(&mut self, account: AccountId) -> &mut Queue {
        self.queues.entry(account).or_default()
    }

    /// What the person did that is over, since this was last asked: nothing more is to come of any
    /// conversation it was done to.
    fn take_over(&mut self) -> BTreeSet<DeedId> {
        if self.let_go.is_empty() {
            return BTreeSet::new();
        }
        let waits: HashSet<DeedId> = self.lookups.values().flat_map(Lookup::deeds).copied().collect();
        let mut over = mem::take(&mut self.let_go);
        over.retain(|deed| !waits.contains(deed));
        over.iter().for_each(|deed| _ = self.changes.remove(deed));
        over
    }

    /// Takes up what an earlier run left to do to conversations `store` has, just opened, whose
    /// servers had yet to say what they have of them: each is asked about in the order it was done.
    pub(super) fn resume(&mut self, store: &MailStore) {
        self.last = store.last_in();
        for (deed, left) in store.deeds() {
            let Some(message) = store.done_to(deed).and_then(|message| store.message(message)) else {
                self.let_go.insert(deed);
                continue;
            };
            self.turns += 1;
            let ask = Ask { account: left.account, message: message.id, deeds: vec![deed], failures: 0 };
            self.step(message.thread, Event::Wanted(ask, Turn::ActedOn(self.turns)));
        }
    }

    /// The person opened the conversations of `messages` or acted on them, as `turn` says, and what
    /// they `did` to each whole, when, as which change: `store` keeps it for what comes. One not
    /// asked about yet is to be, where `store` says its server may have more of it, unless what was
    /// done goes on the messages here alone.
    fn want(
        &mut self,
        store: &mut MailStore,
        messages: &[MessageId],
        turn: fn(u64) -> Turn,
        did: Option<(&Action, Timestamp, Option<ChangeId>)>,
    ) {
        // What came before this has what was done before it done already.
        self.follow_mail(store);
        let older: HashSet<AccountId> =
            store.older_mail(Scope::AllMail).into_iter().map(|behind| behind.account).collect();
        let starts = did.is_none_or(|(action, ..)| action.needs_every_message());
        let mut lookups = self.by_conversation(store);
        for &message in messages {
            let Some((account, thread)) = store.message(message).map(|message| (message.account, message.thread))
            else {
                continue;
            };
            // Taken out as it is met: each conversation once.
            let mut keys = lookups.insert(thread, Vec::new()).unwrap_or_else(|| {
                let starts = starts && older.contains(&account);
                starts.then_some(thread).into_iter().collect()
            });
            // Of one its server has answered for, all is here.
            keys.retain(|key| self.lookups.get(key) != Some(&Lookup::Answered));
            if keys.is_empty() {
                continue;
            }
            self.turns += 1;
            let deed = did.and_then(|(action, at, change)| {
                let deed = store.note_deed(message, action.clone(), at)?;
                self.changes.extend(change.map(|change| (deed, change)));
                Some(deed)
            });
            let ask = Ask { account, message, deeds: deed.into_iter().collect(), failures: 0 };
            for &key in &keys {
                self.step(key, Event::Wanted(ask.clone(), turn(self.turns)));
            }
            if let Some(deed) = deed {
                self.forget_repeated(store, &keys, deed);
            }
        }
    }

    /// Forgets what the person did before `deed` to the conversations `keys` look up that `deed` does
    /// again, and that Undo doesn't take back: opened over and over while its server is out of reach,
    /// a conversation is read once.
    fn forget_repeated(&mut self, store: &MailStore, keys: &[ThreadId], deed: DeedId) {
        let action = |id: DeedId| store.deed(id).map(|deed| &deed.action);
        for &key in keys {
            let before = self.lookups.get(&key).map_or(&[][..], Lookup::deeds).iter().copied();
            let repeated: Vec<DeedId> = before
                .filter(|before| {
                    *before != deed && !self.changes.contains_key(before) && action(*before) == action(deed)
                })
                .collect();
            for repeated in repeated {
                self.step(key, Event::Forgotten(repeated));
            }
        }
    }

    /// The message that conversation `thread`, asked about or to be, is found by now: the one last
    /// opened or acted on, or, that one gone, another of it that is here still, under another name
    /// maybe where its server named it anew as it moved it.
    fn found_by(&self, store: &MailStore, thread: ThreadId) -> Option<MessageId> {
        let ask = self.lookups.get(&thread)?.ask()?;
        let asked = store.message(ask.message).map(|message| message.id);
        let left = || store.thread_members(thread).first().copied();
        asked.or_else(left).or_else(|| ask.deeds.iter().find_map(|&deed| store.done_to(deed)))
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

    /// The conversation of `account` to ask about at `now`, and the message last opened or acted on of
    /// it: none while what is first in turn has yet to wait ([`Queue::due`]).
    fn next(&self, account: AccountId, now: f64) -> Option<(ThreadId, MessageId)> {
        let queue = self.queues.get(&account).filter(|queue| queue.due().is_none_or(|due| due <= now))?;
        let (_, thread) = queue.first()?;
        Some((thread, self.lookups.get(&thread)?.ask()?.message))
    }

    /// Sync last reached `account`'s server `at` then: what failed before may be asked about again at
    /// `now`, in the order each has waited long enough.
    fn reached(&mut self, account: AccountId, at: Timestamp, now: Timestamp) {
        let Some(queue) = self.queues.get_mut(&account) else { return };
        if queue.unreached.is_some_and(|since| !reached_since(since, Some(at), now)) {
            return;
        }
        queue.unreached = None;
        for (_, thread) in queue.failed.clone() {
            self.turns += 1;
            self.step(thread, Event::Reached(now, Turn::ActedOn(self.turns)));
        }
    }

    /// The server asked about conversation `thread` couldn't say, or couldn't be asked.
    fn failed(&mut self, thread: ThreadId) {
        let now = format::now();
        if let Some(account) = self.lookups.get(&thread).and_then(Lookup::ask).map(|ask| ask.account) {
            self.queue(account).unreached = Some(now);
        }
        self.step(thread, Event::Failed(now));
    }

    /// Does to the messages that came to `store` since the last look, whatever brought them, what the
    /// person did to their conversations before they came, but for one that comes in Trash or Junk,
    /// which went there on its own.
    fn follow_mail(&mut self, store: &mut MailStore) {
        let last = mem::replace(&mut self.last, store.last_in());
        if last == self.last || self.lookups.values().all(|lookup| lookup.deeds().is_empty()) {
            return;
        }
        let mut came: HashMap<ThreadId, Vec<MessageId>> = HashMap::new();
        for message in store.came_after(last).filter(|message| !store.is_discarded(message)) {
            came.entry(message.thread).or_default().push(message.id);
        }
        for (thread, keys) in self.by_conversation(store) {
            let Some(messages) = came.remove(&thread) else { continue };
            // Done to several joined into one since, each is done once.
            let of_each = keys.iter().filter_map(|key| self.lookups.get(key)).flat_map(Lookup::deeds);
            let deeds: BTreeSet<DeedId> = of_each.copied().collect();
            for (deed, undo) in store.do_deeds(deeds, &messages, format::now()) {
                self.done.push((self.changes.get(&deed).copied(), undo));
            }
        }
    }

    /// Conversation `thread`, found by `message`, was asked about: what its server has of it is in
    /// `store`, unless it couldn't say, and then maybe some of it. It isn't asked about again, nor is
    /// the one `message` is in now, which the mail that came may have joined it to, unless that is
    /// still to be on its own.
    pub(super) fn answered(&mut self, store: &mut MailStore, thread: ThreadId, message: MessageId, said: bool) {
        // While what the person did to it is known.
        self.follow_mail(store);
        if !said {
            self.failed(thread);
            return;
        }
        self.step(thread, Event::Answered);
        if let Some(joined) = store.message(message).map(|message| message.thread) {
            self.lookups.entry(joined).or_insert(Lookup::Answered);
        }
    }

    /// `account`'s search worker stopped: its server couldn't say what it was being asked.
    pub(super) fn stopped(&mut self, account: AccountId) {
        if let Some(thread) = self.queue(account).asking {
            self.failed(thread);
        }
    }

    /// Forgets what the accounts that aren't `kept` were to be asked about.
    pub(super) fn follow(&mut self, kept: impl Fn(&AccountId) -> bool) {
        let gone = self.queues.iter().filter(|(account, _)| !kept(account)).flat_map(|(_, queue)| queue.threads());
        for thread in gone.collect::<Vec<_>>() {
            self.step(thread, Event::Gone);
        }
        self.queues.retain(|account, _| kept(account));
    }
}

impl Syncs {
    /// When, by the window's clock at `now`, the next conversation may be asked about, of an account
    /// whose server is asked at all: one waiting for its turn, or, while sync stands where it reached
    /// the server, one that failed before. A full pass under way ends with its own wake.
    pub(crate) fn next_lookup(&self, now: f64) -> Option<f64> {
        let at = format::now();
        let asked = self.mail.kept().filter(|(_, syncing)| syncing.state().waits_for_sign_in().is_none());
        let queues = asked.filter_map(|(account, syncing)| Some((syncing, self.threads.queues.get(&account)?)));
        let due = queues.flat_map(|(syncing, queue)| {
            let again = syncing.state().synced_at().and_then(|_| queue.due_again());
            let again = again.map(|again| now + at.duration_until(again).as_secs_f64().max(0.0));
            queue.due().into_iter().chain(again)
        });
        due.min_by(f64::total_cmp)
    }

    /// Has the conversation of `open` asked about, once each time the message open changes, then
    /// asks each account's server about its next, one at a time. Nothing is asked of an account Ore
    /// doesn't keep in step with its server, or one waiting for the person to sign in again. `now` is
    /// the window's clock.
    fn look_up_threads(&mut self, store: &mut MailStore, open: Option<MessageId>, now: f64) {
        if let Some(message) = self.threads.moved(open) {
            self.threads.want(store, &[message], opened, None);
        }
        let states = self.mail.kept().map(|(account, syncing)| (account, syncing.state()));
        let reached = states.filter(|(_, state)| state.waits_for_sign_in().is_none());
        for (account, synced) in reached.map(|(account, state)| (account, state.synced_at())).collect::<Vec<_>>() {
            if let Some(at) = synced {
                self.threads.reached(account, at, format::now());
            }
            while let Some((thread, message)) = self.threads.next(account, now) {
                let message = self.threads.found_by(store, thread).unwrap_or(message);
                // Made as its turn comes: it says all that Ore holds of the account.
                let Some((_, _, search)) = store.thread_search(message) else {
                    self.threads.step(thread, Event::Nothing);
                    continue;
                };
                match self.hand(store, account, Job::Thread { thread, message, search }) {
                    Ok(()) => {
                        self.threads.queue(account).paced = Some(now + APART);
                        self.threads.step(thread, Event::Asked);
                    }
                    Err(_) => self.threads.failed(thread),
                }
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
    pub(crate) fn look_up_threads(&mut self, now: f64) {
        self.syncs.look_up_threads(&mut self.store, self.selection.open(), now);
    }

    /// The person opened the conversation of `message`, reading it whole at `at`: what its server
    /// has of it that Ore lacks is read too, once it comes.
    pub(crate) fn thread_read(&mut self, message: MessageId, at: Timestamp) {
        self.syncs.threads.want(&mut self.store, &[message], opened, Some((&Action::MarkRead(true), at, None)));
    }

    /// The person did `action` at `at`, as `change`, to the conversations of `messages` whole: what
    /// their servers have of them that Ore lacks goes the same way once it comes, asked for where it
    /// wasn't.
    pub(crate) fn threads_changed(&mut self, action: &Action, messages: &[MessageId], at: Timestamp, change: ChangeId) {
        self.syncs.threads.want(&mut self.store, messages, Turn::ActedOn, Some((action, at, Some(change))));
    }

    /// The person took `change` back: it isn't done to what is still to come.
    pub(crate) fn threads_unchanged(&mut self, change: ChangeId) {
        let threads = &mut self.syncs.threads;
        let is_part = |deed: &DeedId| threads.changes.get(deed) == Some(&change);
        let done_to = threads.lookups.iter().flat_map(|(&thread, lookup)| {
            lookup.deeds().iter().copied().filter(is_part).map(move |deed| (thread, deed))
        });
        for (thread, deed) in done_to.collect::<Vec<_>>() {
            threads.step(thread, Event::Forgotten(deed));
        }
    }

    /// The mail was opened: what an earlier run left to do to conversations whose servers had yet to
    /// say what they have of them is taken up.
    pub(crate) fn resume_threads(&mut self) {
        self.syncs.threads.resume(&self.store);
    }

    /// Does to what came of the conversations asked about, or to be, what the person did to each
    /// before it came, as part of the same change, so Undo takes both back, and has the store forget
    /// what is over. Called before what came is saved: the next run takes mail it finds here to have
    /// had it done. Whether that changed any.
    pub(crate) fn finish_threads(&mut self) -> bool {
        let threads = &mut self.syncs.threads;
        threads.follow_mail(&mut self.store);
        for deed in threads.take_over() {
            self.store.forget_deed(deed);
        }
        let done = mem::take(&mut threads.done);
        let changed = !done.is_empty();
        for (change, undo) in done {
            if let Some(change) = change {
                self.history.join(change, undo);
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests;
