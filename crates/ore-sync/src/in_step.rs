//! (Tests only.) An account kept in step with its server through whatever may happen, in orders drawn
//! at random: the person reads, stars, files, snoozes and mutes mail here ([`person`]) while other
//! devices do so there, mail arrives, some of it for a filter to file, the way to the server breaks at any
//! word said on it, workers are lost, Ore is closed and opened again from its file, mailboxes are
//! numbered anew and the person's folder renamed or deleted, and the clock moves on. Then nothing more
//! happens but time, and it is checked that
//!
//! - what Ore shows is what the server has: each message once, where the server has it, marked as it is;
//! - what the person did last to a message no one else touched is what the server has;
//! - no message was lost, and none was made two of;
//! - nothing waits any more to be asked.
//!
//! And all along, that no message arrives twice, that the filter and muted conversations keep theirs out
//! of the Inbox, that nothing is refused but what has nowhere to go, and that Ore opens as it was closed.
//!
//! The server is any that can be looked at and changed from elsewhere ([`Elsewhere`]): those in memory
//! the sessions are tested against, and real ones ([`real`]). A run that goes wrong says the seed it was
//! drawn from and what happened in it.

mod flaky;
mod imap;
mod person;
mod real;

use std::collections::{BTreeMap, BTreeSet};
use std::panic::{self, AssertUnwindSafe};
use std::thread;

use jiff::SignedDuration;
use ore_core::filter::{Actions, Criteria, Filter};
use ore_core::sync::mail::{Event, State};
use ore_core::{
    Account, AccountEdit, AccountId, Call, ChangeSet, Flags, MailStore, MailboxRole, MessageId, Placement, Provider,
    RemoteMailboxId, Request, Scope, ServerCopy, ServerError, SyncScope, SyncState, Timestamp, Undo, Work,
};
use ore_store::Database;

pub(crate) use flaky::{Flaky, Fuse};
pub(crate) use imap::flaky_dial;

use crate::dice::Dice;
use crate::{Answer, Done, Job, Kept, Performed, Reply, Session, Syncing, run};
use person::LastWord;

const ACCOUNT: AccountId = AccountId(1);

/// The roles of the account's mailboxes, one of each, the person's own folder among them.
const ROLES: [MailboxRole; 7] = [
    MailboxRole::Inbox,
    MailboxRole::Archive,
    MailboxRole::Junk,
    MailboxRole::Trash,
    MailboxRole::Sent,
    MailboxRole::Drafts,
    MailboxRole::Custom,
];

/// What the subject of mail the person's filter archives and marks read starts with.
const BULLETIN: &str = "Bulletin";

/// How a message stands: the mailboxes it is in, by the server's names for them, and how it is marked.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Standing {
    pub mailboxes: BTreeSet<String>,
    pub seen: bool,
    pub flagged: bool,
}

/// A copy of a message as the server has it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Held {
    pub subject: String,
    /// The server's name for it.
    pub name: String,
    pub standing: Standing,
}

/// What another device does to a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Deed {
    Read(bool),
    Flag(bool),
    /// To the mailbox of this role, or the person's own folder.
    Move(MailboxRole),
    /// Gone for good, whatever mailbox it was in.
    Delete,
}

/// A server as it is looked at and changed from elsewhere than Ore: another device, and mail arriving.
/// Its account has one folder of the person's own, and a message is told by its subject.
pub(crate) trait Elsewhere {
    fn provider(&self) -> Provider;

    /// A session with it, as the account's worker holds.
    fn session(&self) -> Box<dyn Session>;

    /// A message called `subject` arrives in the Inbox at `now`, an answer to the one called so but for
    /// the "Re: " it starts with, if it does.
    fn deliver(&mut self, subject: &str, now: Timestamp);

    /// Another device does `deed` to the message called `subject`: whether it was there to do it to.
    fn does(&mut self, deed: Deed, subject: &str) -> bool;

    /// What the server calls the mailbox of `role` now.
    fn called(&self, role: MailboxRole) -> &str;

    /// The server numbers the mailbox of `role` anew, as one rebuilt does: whether this one can.
    fn renumbers(&mut self, role: MailboxRole) -> bool;

    /// Another device gives the person's own folder another name, or, its mail not `kept`, deletes it and
    /// makes another of its name.
    fn replaces_folder(&mut self, kept: bool);

    /// Every copy of every message there is there now.
    fn held(&mut self) -> Vec<Held>;

    /// Sessions' connections break after this many more words are said over them; none, and they hold.
    fn breaks_after(&mut self, words: Option<usize>);
}

/// What a run draws from.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Weather {
    /// How many things happen.
    pub steps: usize,
    /// Whether the way to the server breaks, and workers are lost.
    pub breaks: bool,
    /// Whether other devices change what the person has.
    pub others: bool,
    /// Whether mailboxes are numbered anew, and the person's own folder renamed or deleted elsewhere.
    pub upheaval: bool,
}

/// What Ore's file is to keep of the account, for it to open as it was closed.
#[derive(Debug, PartialEq, Eq)]
struct OnFile {
    messages: BTreeMap<MessageId, KeptMessage>,
    /// How far each mailbox was read, and what is known and let go of there.
    states: Vec<SyncState>,
    /// How much its server is yet to be asked.
    unsent: usize,
}

/// A message as Ore's file is to keep it.
#[derive(Debug, PartialEq, Eq)]
struct KeptMessage {
    subject: String,
    standing: Standing,
    copy: Option<ServerCopy>,
    request: Option<Request>,
    waiting: Option<Timestamp>,
    snoozed: Option<Timestamp>,
}

struct Run<'s, S: Elsewhere> {
    server: &'s mut S,
    session: Box<dyn Session>,
    store: MailStore,
    /// Ore's file, once it was closed: it has the store as it was then.
    file: Option<Database>,
    syncing: Syncing,
    now: Timestamp,
    /// The job with the worker, and what came of it once it is done.
    job: Option<Job>,
    done: Option<Done>,
    delivered: Vec<String>,
    said: BTreeMap<String, LastWord>,
    /// Those changed elsewhere that Ore isn't known to have heard of yet: whose word stands when both ends
    /// change one at once is no one's to say, only that both agree.
    contested: BTreeSet<String>,
    /// Those someone deleted for good.
    deleted: BTreeSet<String>,
    /// Those the person deleted for good while they were being changed elsewhere, which may stay.
    unsure: BTreeSet<String>,
    /// Those someone changed elsewhere, ever.
    touched: BTreeSet<String>,
    /// Those that were in a mailbox as it was numbered anew: their names there are others than Ore knew.
    renumbered: BTreeSet<String>,
    /// Those that arrived here.
    arrived: BTreeSet<String>,
    /// What takes back the last thing the person did, to which message.
    undo: Option<(Undo, String)>,
    log: Vec<String>,
}

/// Whatever happens to an account on `server` in each of `runs` runs, it ends in step.
pub(crate) fn ends_in_step<S: Elsewhere>(runs: u64, weather: Weather, mut server: impl FnMut() -> S) {
    in_each_run(runs, |dice, log| {
        let mut server = server();
        let mut run = Run::new(&mut server);
        let ended = panic::catch_unwind(AssertUnwindSafe(|| run.through(dice, weather)));
        *log = std::mem::take(&mut run.log);
        ended
    });
}

/// Has `one` run as often as `runs` says, each drawn from a seed of its own and saying what happened in
/// it, and says which ended wrong. `ORE_RUNS` in the environment makes them so many times as many, to
/// look for what is rare; `ORE_SEED` plays the one drawn from that seed alone.
fn in_each_run(runs: u64, mut one: impl FnMut(&mut Dice, &mut Vec<String>) -> thread::Result<()>) {
    #[expect(clippy::disallowed_methods, reason = "how long to look, and at what, is the caller's to say")]
    let said = |name: &str| std::env::var(name).ok().and_then(|said| said.parse::<u64>().ok());
    let seeds = said("ORE_SEED").map_or(1..=runs * said("ORE_RUNS").unwrap_or(1), |seed| seed..=seed);
    let runs = seeds.clone().count();
    let mut wrong = Vec::new();
    for seed in seeds {
        let mut log = Vec::new();
        let ended = panic::catch_unwind(AssertUnwindSafe(|| one(&mut Dice::of(seed), &mut log)));
        if let Err(why) | Ok(Err(why)) = ended {
            let why = why
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| why.downcast_ref::<&str>().map(|why| (*why).to_owned()));
            wrong.push((seed, why.unwrap_or_default(), log));
        }
    }
    let Some((seed, _, log)) = wrong.iter().min_by_key(|(_, _, log)| log.len()) else { return };
    let each: Vec<String> = wrong.iter().map(|(seed, why, _)| format!("seed {seed}: {why}")).collect();
    let (count, each, log) = (wrong.len(), each.join("\n"), log.join("\n"));
    panic!("{count} of {runs} runs ended wrong:\n{each}\n\nThe shortest, seed {seed}:\n{log}");
}

impl<'s, S: Elsewhere> Run<'s, S> {
    /// The account as its first full pass leaves it, with a little mail in it.
    fn new(server: &'s mut S) -> Self {
        let now = Timestamp::from_second(1_796_600_000).unwrap();
        let mut store = MailStore::new();
        store.add_account(Account::new(ACCOUNT, server.provider(), "me@example.com", "Me"), Vec::new()).unwrap();
        let filter = Filter {
            criteria: Criteria { subject: BULLETIN.to_owned(), ..Criteria::default() },
            actions: Actions { skip_inbox: true, mark_read: true, ..Actions::default() },
        };
        store.edit_account(ACCOUNT, AccountEdit::Filters(vec![filter])).unwrap();
        let session = server.session();
        Self {
            server,
            session,
            store,
            file: None,
            syncing: Syncing::new(ACCOUNT, now),
            now,
            job: None,
            done: None,
            delivered: Vec::new(),
            said: BTreeMap::new(),
            contested: BTreeSet::new(),
            deleted: BTreeSet::new(),
            unsure: BTreeSet::new(),
            touched: BTreeSet::new(),
            renumbered: BTreeSet::new(),
            arrived: BTreeSet::new(),
            undo: None,
            log: Vec::new(),
        }
    }

    fn through(&mut self, dice: &mut Dice, weather: Weather) {
        // Making a file takes as long as all else in a run.
        let is_closed = dice.below(4) == 0;
        (1..=4).for_each(|n| self.arrives(format!("Note {n}")));
        self.settles(1);
        for _ in 0..weather.steps {
            match dice.below(24) {
                0..=4 => self.person_does(dice),
                5 => self.person_takes_back(),
                6..=8 if weather.others => self.other_does(dice),
                9 | 10 => self.something_arrives(dice),
                11..=13 => self.works(),
                14..=16 => self.answers(),
                17 if weather.breaks => {
                    let words = (dice.below(3) > 0).then(|| dice.below(12));
                    self.logs(format!("the way breaks after {words:?}"));
                    self.server.breaks_after(words);
                }
                18 if weather.breaks && dice.below(4) == 0 => self.loses_worker(),
                19 if is_closed => self.reopens(dice),
                20 if weather.upheaval => self.is_upset(dice),
                _ => self.passes(*dice.one_of(&[1, 3, 6, 20, 60, 400])),
            }
        }
        self.server.breaks_after(None);
        self.logs("the weather clears".to_owned());
        self.hears(Event::Refresh);
        self.settles(14);
        self.is_in_step();
    }

    fn logs(&mut self, what: String) {
        self.log.push(format!("{:>6} {what}", self.now.as_second() - 1_796_600_000));
    }

    /// Mail of its own arrives, some for the filter, or an answer to what came before.
    fn something_arrives(&mut self, dice: &mut Dice) {
        let n = self.delivered.len() + 1;
        let subject = match dice.below(4) {
            0 => format!("Re: {}", dice.one_of(&self.delivered)),
            1 => format!("{BULLETIN} {n}"),
            _ => format!("Note {n}"),
        };
        if !self.delivered.contains(&subject) {
            self.arrives(subject);
        }
    }

    fn arrives(&mut self, subject: String) {
        self.server.deliver(&subject, self.now);
        self.logs(format!("{subject} arrives"));
        self.delivered.push(subject);
    }

    /// What the server called the mailbox of `role` when Ore last heard.
    fn called(&self, role: MailboxRole) -> String {
        let mailbox = self.store.mailbox_with_role(ACCOUNT, role).and_then(|mailbox| mailbox.remote.as_ref());
        mailbox.expect("one of each").to_string()
    }

    /// Whether the server has a mailbox it calls `name` now.
    fn is_mailbox(&self, name: &str) -> bool {
        ROLES.iter().any(|role| self.server.called(*role) == name)
    }

    fn placed(&self, placement: &Placement) -> Standing {
        let name = |id| self.store.mailbox(id).and_then(|mailbox| mailbox.remote.as_ref()).map(ToString::to_string);
        let is = |flag| placement.flags.contains(flag);
        Standing {
            mailboxes: placement.mailboxes.iter().copied().filter_map(name).collect(),
            seen: is(Flags::SEEN),
            flagged: is(Flags::FLAGGED),
        }
    }

    /// How message `id` shows here.
    fn standing(&self, id: MessageId) -> Standing {
        self.placed(&Placement::of(self.store.message(id).unwrap()))
    }

    /// Every message shown here, with its subject.
    fn shown(&self) -> Vec<(String, MessageId)> {
        let mut shown = BTreeSet::new();
        let mailboxes = self.store.mailboxes_of(ACCOUNT).map(|mailbox| Scope::Mailbox(mailbox.id));
        for scope in mailboxes.chain([Scope::AllMail]) {
            let listed = self.store.messages_in(scope).into_iter();
            shown.extend(listed.map(|id| (self.store.message(id).unwrap().subject.clone(), id)));
        }
        shown.into_iter().collect()
    }

    fn other_does(&mut self, dice: &mut Dice) {
        let subject = dice.one_of(&self.delivered).clone();
        let deed = match dice.below(10) {
            0 | 1 => Deed::Read(dice.below(3) > 0),
            2 | 3 => Deed::Flag(dice.below(2) == 0),
            4..=8 => Deed::Move(*dice.one_of(&[
                MailboxRole::Archive,
                MailboxRole::Trash,
                MailboxRole::Inbox,
                MailboxRole::Junk,
                MailboxRole::Custom,
            ])),
            _ => Deed::Delete,
        };
        let done = self.server.does(deed, &subject);
        self.logs(format!("elsewhere: {deed:?} of {subject}{}", if done { "" } else { ", which isn't there" }));
        if !done {
            return;
        }
        self.is_touched(&subject);
        if self.deleted.remove(&subject) {
            self.unsure.insert(subject.clone());
        }
        if deed == Deed::Delete {
            self.unsure.remove(&subject);
            self.deleted.insert(subject);
        }
    }

    /// Something was done elsewhere to the message called `subject`: whatever the person did to it before,
    /// they don't have the last word.
    fn is_touched(&mut self, subject: &str) {
        self.said.remove(subject);
        self.contested.insert(subject.to_owned());
        self.touched.insert(subject.to_owned());
    }

    /// A mailbox is numbered anew on the server, or the person's own folder replaced elsewhere.
    fn is_upset(&mut self, dice: &mut Dice) {
        let role = *dice.one_of(&[MailboxRole::Inbox, MailboxRole::Archive, MailboxRole::Trash, MailboxRole::Custom]);
        let mailbox = self.server.called(role).to_owned();
        let there = self.server.held().into_iter().filter(|held| held.standing.mailboxes.contains(&mailbox));
        let there: BTreeSet<String> = there.map(|held| held.subject).collect();
        if role != MailboxRole::Custom {
            if self.server.renumbers(role) {
                self.logs(format!("elsewhere: {mailbox} is numbered anew"));
                // What Ore was to delete there it knew by a name that is no more.
                for subject in there.intersection(&self.deleted.clone()) {
                    self.deleted.remove(subject);
                    self.said.remove(subject);
                    self.unsure.insert(subject.clone());
                }
                self.renumbered.extend(there);
            }
            return;
        }
        let is_kept = dice.below(2) == 0;
        self.server.replaces_folder(is_kept);
        self.logs(format!("elsewhere: {mailbox} {}", if is_kept { "is renamed" } else { "is deleted, for another" }));
        // What was on its way there has nowhere to go, or goes where all was deleted since.
        let called = [mailbox, self.called(role)];
        let was_to_go = |word: &LastWord| word.mailboxes.iter().flatten().any(|to| called.contains(to));
        let on_its_way = self.said.iter().filter(|(_, word)| was_to_go(word)).map(|(subject, _)| subject.clone());
        on_its_way.collect::<Vec<_>>().iter().for_each(|subject| self.is_touched(subject));
        for subject in there {
            self.is_touched(&subject);
            if !is_kept {
                self.unsure.remove(&subject);
                self.deleted.insert(subject);
            }
        }
    }

    /// The worker starts what there is for it to do, and does it.
    fn works(&mut self) {
        if self.done.is_some() {
            return;
        }
        if self.job.is_none() {
            self.job = self.syncing.wake(&mut self.store, self.now);
        }
        if let Some(job) = self.job.take() {
            let doing = asked(&job);
            let done = run(&mut *self.session, job);
            self.logs(format!("the worker: {doing}\n         -> {}", told(&done)));
            if let Done::Performed(Performed { answers, .. }) = &done {
                answers.iter().for_each(|answer| self.has_reason_to_refuse(answer));
            }
            self.done = Some(done);
        }
    }

    /// The server refuses only to file mail in a mailbox it has no more.
    fn has_reason_to_refuse(&self, Answer { call, reply }: &Answer) {
        let Reply::Refused { why, .. } = reply else { return };
        let is_there = |to: &RemoteMailboxId| self.is_mailbox(to.as_str());
        let has_nowhere_to_go = matches!(&call.work, Work::Change(change) if !change.mailboxes().all(is_there));
        assert!(has_nowhere_to_go, "the server refused {call:?}: {why:?}");
    }

    /// What the worker did is taken in.
    fn answers(&mut self) {
        let Some(done) = self.done.take() else { return };
        let quiet = self.quiet(&done);
        let turn = self.ore_does(|run| run.syncing.finished(&mut run.store, done, run.now));
        self.logs(format!("taken in; next {}", turn.job.as_ref().map_or("nothing".to_owned(), asked)));
        for message in turn.news.arrived.iter().filter_map(|id| self.store.message(*id)) {
            let subject = &message.subject;
            let is_new = self.arrived.insert(subject.clone()) || self.touched.contains(subject);
            assert!(is_new, "{subject} arrived a second time");
        }
        for (call, why) in turn.news.refused {
            // The person hears of it, and it stays as it was.
            self.logs(format!("refused: {call:?}: {why:?}"));
            for id in call.references.iter().filter_map(|name| self.store.message_named(ACCOUNT, name)) {
                self.said.remove(&self.store.message(id).unwrap().subject);
            }
        }
        self.job = turn.job;
        if quiet.is_empty() {
            return;
        }
        let inbox = self.called(MailboxRole::Inbox);
        for (subject, id) in self.shown().into_iter().filter(|(subject, _)| quiet.contains(subject)) {
            let standing = self.standing(id);
            let is_filed = !standing.mailboxes.contains(&inbox) && (standing.seen || !subject.contains(BULLETIN));
            assert!(is_filed, "{subject} wasn't kept out of the Inbox: {}", brief(&standing));
        }
    }

    /// What is new here of what the worker read of the Inbox, past where it was read before, that is to be
    /// kept out of there: by the person's filter, or with the muted conversation it comes to, which is one
    /// for as long as what was muted of it is there.
    fn quiet(&self, done: &Done) -> BTreeSet<String> {
        let Done::Synced(Ok(changes)) = done else { return BTreeSet::new() };
        let inbox = SyncScope::Mailbox(RemoteMailboxId::new(self.called(MailboxRole::Inbox)));
        let was_read = self.store.sync_state(ACCOUNT, &inbox).progress.has_caught_up();
        if changes.scope != inbox || changes.reset || !was_read || changes.upserts.is_empty() {
            return BTreeSet::new();
        }
        let shown: BTreeMap<String, MessageId> = self.shown().into_iter().collect();
        let is_muted = |id: MessageId| {
            let name = self.store.server_copy(id).and_then(|copy| copy.reference.as_ref());
            let is_there = name.is_some_and(|name| !changes.vanished.contains(name));
            self.store.is_muted(id) && is_there && !self.store.is_junk(self.store.message(id).unwrap())
        };
        let is_quiet = |subject: &String| {
            let answered = subject.strip_prefix("Re: ").and_then(|answered| shown.get(answered));
            let is_for_filter = subject.contains(BULLETIN);
            !shown.contains_key(subject) && (is_for_filter || answered.is_some_and(|id| is_muted(*id)))
        };
        changes.upserts.iter().map(|header| header.subject.clone()).filter(is_quiet).collect()
    }

    fn hears(&mut self, event: Event) {
        if self.job.is_none() && self.done.is_none() {
            self.job = self.syncing.handle(&mut self.store, event, self.now);
        } else {
            let job = self.syncing.handle(&mut self.store, event, self.now);
            assert!(job.is_none(), "two jobs at once");
        }
    }

    fn loses_worker(&mut self) {
        self.logs("the worker is lost".to_owned());
        (self.job, self.done) = (None, None);
        self.session = self.server.session();
        self.syncing.lost_worker(&mut self.store, ServerError::Garbled("It panicked.".to_owned()), self.now);
    }

    /// Ore is closed, with what the worker was at yet to be answered, and opened again from its file: as it
    /// was, down to what it knows of its server and is yet to ask of it.
    fn reopens(&mut self, dice: &mut Dice) {
        let turns_away = dice.below(2) == 0;
        if turns_away {
            self.store.end_hold(self.now);
        }
        self.logs(format!("Ore is closed{}, and opened again", if turns_away { " in its own time" } else { "" }));
        let (closed, muted) = (self.kept(), self.muted());
        let file = self.file.get_or_insert_with(|| Database::in_memory().unwrap());
        file.save(&self.store.take_changes()).unwrap();
        self.store = file.load().unwrap();
        assert_eq!(self.kept(), closed, "Ore opened (left) isn't as it was closed (right)");
        assert!(muted.is_subset(&self.muted()), "Ore opened has {muted:?} muted no more");
        (self.job, self.done, self.undo) = (None, None, None);
        self.session = self.server.session();
        self.syncing = Syncing::new(ACCOUNT, self.now);
    }

    /// What Ore's file is to keep of the account.
    fn kept(&self) -> OnFile {
        let messages = self.shown().into_iter().map(|(subject, id)| {
            let reopened = |request: &Request| Request { stage: request.stage.reopened(), ..request.clone() };
            let message = KeptMessage {
                subject,
                standing: self.standing(id),
                copy: self.store.server_copy(id).cloned(),
                request: self.store.request(id).map(reopened),
                waiting: self.store.waiting_since(id),
                snoozed: self.store.snoozed_until(id),
            };
            (id, message)
        });
        let scopes = self.store.mailboxes_of(ACCOUNT).filter_map(|mailbox| mailbox.remote.clone());
        let states = scopes.map(|scope| self.store.sync_state(ACCOUNT, &SyncScope::Mailbox(scope)));
        OnFile { messages: messages.collect(), states: states.collect(), unsent: self.store.unsent_changes(ACCOUNT) }
    }

    /// The messages of muted conversations, but for those with junk in them: opened, Ore takes junk's word
    /// for no conversation it is of.
    fn muted(&self) -> BTreeSet<MessageId> {
        let is_kept = |id: &MessageId| self.store.message(*id).is_some_and(|message| !self.store.is_junk(message));
        let has_no_junk = |id: &MessageId| {
            let thread = self.store.message(*id).unwrap().thread;
            self.store.thread_members(thread).iter().all(is_kept)
        };
        let muted = self.shown().into_iter().map(|(_, id)| id).filter(|id| self.store.is_muted(*id));
        muted.filter(has_no_junk).collect()
    }

    fn passes(&mut self, seconds: i64) {
        self.goes_on_to(self.now + SignedDuration::from_secs(seconds));
    }

    /// The clock moves on to `now`, and what is snoozed until then comes back.
    fn goes_on_to(&mut self, now: Timestamp) {
        self.now = now;
        if self.store.snooze_due().is_some_and(|due| due <= now) {
            let woken = self.person_has(|run| run.store.wake_snoozed(run.now));
            self.logs(format!("{woken:?} are back"));
        }
    }

    /// Time goes by, with nothing else happening, until `passes` full passes have ended.
    fn settles(&mut self, passes: usize) {
        let mut ended = 0;
        for _ in 0..4_000 {
            self.works();
            self.answers();
            if self.job.is_some() || self.done.is_some() {
                continue;
            }
            let State::Resting { .. } = self.syncing.state() else {
                self.passes(30);
                continue;
            };
            let wakes = self.syncing.next_wake(&self.store).expect("something always moves it on");
            if wakes > self.now + SignedDuration::from_mins(4) {
                ended += 1;
                if ended == passes {
                    return;
                }
            }
            self.goes_on_to(self.now.max(wakes));
        }
        panic!("it never comes to rest");
    }

    fn is_in_step(&mut self) {
        let mut there = self.server.held();
        there.sort();
        let mut here: Vec<Held> = (self.shown().into_iter())
            .map(|(subject, id)| {
                let name = self.store.server_copy(id).and_then(|copy| copy.reference.as_ref()).map(ToString::to_string);
                let name = name.unwrap_or_default();
                Held { subject, name, standing: self.standing(id) }
            })
            .collect();
        here.sort();
        assert_eq!(here, there, "what is here (left) isn't what the server has (right)");
        for subject in &self.delivered {
            let copies = there.iter().filter(|held| held.subject == *subject).count();
            let expected = usize::from(!self.deleted.contains(subject));
            let is_unsure = self.unsure.contains(subject) && copies == 0;
            assert!(copies == expected || is_unsure, "the server has {copies} of {subject}, not {expected}");
        }
        for (subject, word) in &self.said {
            let Some(Held { standing, .. }) = there.iter().find(|held| held.subject == *subject) else { continue };
            assert!(!word.deleted, "{subject} was deleted here for good, and is there still: {}", brief(standing));
            assert!(
                word.holds_of(standing),
                "the person's last word on {subject}, {word:?}, isn't what the server has: {}",
                brief(standing)
            );
        }
        let waiting = self.store.requests_due(ACCOUNT);
        assert_eq!(waiting, None, "something still waits to be asked");
    }
}

/// How `standing` reads in the log of a run.
fn brief(standing: &Standing) -> String {
    let mark = |on, mark| if on { mark } else { "" };
    let mailboxes: Vec<&str> = standing.mailboxes.iter().map(String::as_str).collect();
    format!("{}{}{}", mailboxes.join("+"), mark(standing.seen, " read"), mark(standing.flagged, " flagged"))
}

/// What `job` asks, for the log of a run.
fn asked(job: &Job) -> String {
    match job {
        Job::List => "list".to_owned(),
        Job::Perform { calls, saves } => {
            let calls: Vec<String> = calls
                .iter()
                .map(|Call { work, references, tries, .. }| format!("{work:?} of {references:?}, try {tries}"))
                .collect();
            format!("perform {} and {} saves", calls.join("; "), saves.len())
        }
        Job::Reread(references) => format!("reread {references:?}"),
        Job::Sync { scope, state } | Job::Older { scope, state } => {
            let mut known: Vec<String> = state.known.iter().map(ToString::to_string).collect();
            known.sort();
            format!("read {scope:?} from {:?} knowing {known:?}", state.progress.cursor)
        }
    }
}

/// What came of a job, for the log of a run.
fn told(done: &Done) -> String {
    let changes = |changes: &ChangeSet| {
        let upserts: Vec<String> = (changes.upserts.iter())
            .map(|header| format!("{} is {:?} {:?}", header.reference, header.subject, header.flags))
            .collect();
        format!(
            "reset {}, upserts {upserts:?}, flags {:?}, placements {:?}, changed {:?}, vanished {:?}, left out {:?}, to {:?}",
            changes.reset,
            changes.flags,
            changes.placements,
            changes.changed,
            changes.vanished,
            changes.left_out,
            changes.cursor,
        )
    };
    match done {
        Done::Listed(listed) => format!("{:?}", listed.as_ref().map(|listing| listing.mailboxes.len())),
        Done::Synced(Ok(synced)) => changes(synced),
        Done::Synced(Err(why)) => format!("{why:?}"),
        Done::Performed(performed) => format!("{:?}, then {:?}", performed.answers, performed.failure),
        Done::Reread(reread) => format!("{:?}, then {:?}", reread.answers, reread.failure),
    }
}

/// The name of the mailbox the server gives `role`, among those `session` lists.
fn name_of(session: &mut dyn Session, role: MailboxRole) -> RemoteMailboxId {
    let listed = session.mailboxes().expect("the server lists its mailboxes");
    listed.into_iter().find(|mailbox| mailbox.role == role).expect("one of each").id
}
