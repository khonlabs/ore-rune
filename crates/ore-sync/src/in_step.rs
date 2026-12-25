//! (Tests only.) An account kept in step with its server through whatever may happen, in orders drawn
//! at random: the person reads, stars and files mail here while other devices do so there, mail
//! arrives, the way to the server breaks at any word said on it, workers are lost, and the clock moves
//! on. Then nothing more happens but time, and it is checked that
//!
//! - what Ore shows is what the server has: each message once, where the server has it, marked as it is;
//! - what the person did last to a message no one else touched is what the server has;
//! - no message was lost, and none was made two of;
//! - nothing waits any more to be asked.
//!
//! The server is any that can be looked at and changed from elsewhere ([`Elsewhere`]): those in memory
//! the sessions are tested against, and real ones ([`real`]). A run that goes wrong says the seed it was
//! drawn from and what happened in it.

mod flaky;
mod imap;
mod real;

use std::collections::{BTreeMap, BTreeSet};
use std::panic::{self, AssertUnwindSafe};
use std::thread;

use jiff::SignedDuration;
use ore_core::sync::mail::{Event, State};
use ore_core::{
    Account, AccountId, Action, Call, ChangeSet, Flags, MailIntent, MailStore, MailboxRole, Message, MessageId,
    Placement, Provider, RemoteMailboxId, Timestamp, Undo,
};

pub(crate) use flaky::{Flaky, Fuse};
pub(crate) use imap::flaky_dial;

use crate::dice::Dice;
use crate::{Done, Job, Kept, Session, Syncing, run};

const ACCOUNT: AccountId = AccountId(1);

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

    /// A message called `subject` arrives in the Inbox at `now`.
    fn deliver(&mut self, subject: &str, now: Timestamp);

    /// Another device does `deed` to the message called `subject`: whether it was there to do it to.
    fn does(&mut self, deed: Deed, subject: &str) -> bool;

    /// Every copy of every message there is there now.
    fn held(&mut self) -> Vec<Held>;

    /// Sessions' connections break after this many more words are said over them; none, and they hold.
    fn breaks_after(&mut self, words: Option<usize>);
}

/// What the person last did of a message that nothing done elsewhere has touched since, as it then
/// showed: none of what they left as it was, or that someone else had a hand in.
#[derive(Clone, Debug, Default)]
struct LastWord {
    mailboxes: Option<BTreeSet<String>>,
    seen: Option<bool>,
    flagged: Option<bool>,
    deleted: bool,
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
}

struct Run<'s, S: Elsewhere> {
    server: &'s mut S,
    session: Box<dyn Session>,
    store: MailStore,
    syncing: Syncing,
    now: Timestamp,
    /// The job with the worker, and what came of it once it is done.
    job: Option<Job>,
    done: Option<Done>,
    delivered: usize,
    said: BTreeMap<String, LastWord>,
    /// Those changed elsewhere that Ore isn't known to have heard of yet: whose word stands when both ends
    /// change one at once is no one's to say, only that both agree.
    contested: BTreeSet<String>,
    /// Those someone deleted for good.
    deleted: BTreeSet<String>,
    /// Those the person deleted for good while they were being changed elsewhere, which may stay.
    unsure: BTreeSet<String>,
    /// What takes back the last thing the person did, to which messages.
    undo: Option<(Undo, Vec<String>)>,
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
/// look for what is rare.
fn in_each_run(runs: u64, mut one: impl FnMut(&mut Dice, &mut Vec<String>) -> thread::Result<()>) {
    #[expect(clippy::disallowed_methods, reason = "how long to look is the caller's to say")]
    let times = std::env::var("ORE_RUNS").ok().and_then(|times| times.parse().ok()).unwrap_or(1);
    let runs = runs * times;
    let mut wrong = Vec::new();
    for seed in 1..=runs {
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
        let session = server.session();
        Self {
            server,
            session,
            store,
            syncing: Syncing::new(ACCOUNT, now),
            now,
            job: None,
            done: None,
            delivered: 0,
            said: BTreeMap::new(),
            contested: BTreeSet::new(),
            deleted: BTreeSet::new(),
            unsure: BTreeSet::new(),
            undo: None,
            log: Vec::new(),
        }
    }

    fn through(&mut self, dice: &mut Dice, weather: Weather) {
        (0..4).for_each(|_| self.arrives());
        self.settles(1);
        for _ in 0..weather.steps {
            match dice.below(20) {
                0..=4 => self.person_does(dice),
                5 => self.person_takes_back(),
                6..=8 if weather.others => self.other_does(dice),
                9 => self.arrives(),
                10..=12 => self.works(),
                13..=15 => self.answers(),
                16 if weather.breaks => {
                    let words = (dice.below(3) > 0).then(|| dice.below(12));
                    self.logs(format!("the way breaks after {words:?}"));
                    self.server.breaks_after(words);
                }
                17 if weather.breaks && dice.below(4) == 0 => self.loses_worker(),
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

    fn arrives(&mut self) {
        self.delivered += 1;
        let subject = format!("Note {}", self.delivered);
        self.server.deliver(&subject, self.now);
        self.logs(format!("{subject} arrives"));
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

    /// How a message shows here.
    fn standing(&self, message: &Message) -> Standing {
        self.placed(&Placement::of(message))
    }

    /// Every message shown here, with its subject.
    fn shown(&self) -> Vec<(String, MessageId)> {
        let mut shown = BTreeSet::new();
        for mailbox in self.store.mailboxes_of(ACCOUNT) {
            let listed = self.store.messages_in(ore_core::Scope::Mailbox(mailbox.id));
            shown.extend(listed.into_iter().map(|id| (self.store.message(id).unwrap().subject.clone(), id)));
        }
        shown.extend(
            (self.store.messages_in(ore_core::Scope::AllMail).into_iter())
                .map(|id| (self.store.message(id).unwrap().subject.clone(), id)),
        );
        shown.into_iter().collect()
    }

    fn person_does(&mut self, dice: &mut Dice) {
        let shown = self.shown();
        if shown.is_empty() {
            return;
        }
        let (subject, id) = dice.one_of(&shown).clone();
        let custom = self.store.mailbox_with_role(ACCOUNT, MailboxRole::Custom).map(|mailbox| mailbox.id);
        let action = match dice.below(12) {
            0 | 1 => Action::MarkRead(dice.below(3) > 0),
            2 | 3 => Action::Flag(dice.below(2) == 0),
            4 | 5 => Action::Archive,
            6 => Action::Trash,
            7 => Action::MarkJunk,
            8 | 9 => Action::MoveToInbox,
            10 => match custom {
                Some(to) => Action::Move { to, from: None },
                None => return,
            },
            _ => Action::DeleteForever,
        };
        let message = self.store.message(id).unwrap();
        if action == Action::DeleteForever && !self.store.is_discarded(message) {
            return;
        }
        let before = self.standing(message);
        self.logs(format!("the person: {action:?} of {subject}, in {}", brief(&before)));
        self.settles_contest(&subject, id);
        let undo = self.store.apply(&MailIntent::one(action.clone(), id), self.now).unwrap();
        if action == Action::DeleteForever {
            if self.contested.contains(&subject) {
                self.unsure.insert(subject);
            } else {
                self.said.insert(subject.clone(), LastWord { deleted: true, ..LastWord::default() });
                self.deleted.insert(subject);
            }
            return;
        }
        self.has_the_last_word(&subject, id, &before);
        self.undo = Some((undo, vec![subject]));
    }

    /// The person is about to change the message `id`, called `subject`: once Ore knows how the server
    /// has it, what was done to it elsewhere was heard of, and the person has the last word again.
    fn settles_contest(&mut self, subject: &str, id: MessageId) {
        // Seen where it went and not yet gone from where it was, it shows as two: one is no more.
        if self.shown().iter().filter(|(shown, _)| shown == subject).count() > 1 {
            self.contested.insert(subject.to_owned());
        }
        if self.contested.contains(subject)
            && let Some(copy) = self.store.server_copy(id)
            && let Some(name) = &copy.reference
        {
            let known = (name.to_string(), self.placed(&copy.placement()));
            if self.server.held().into_iter().any(|held| (held.name, held.standing) == known) {
                self.contested.remove(subject);
            }
        }
    }

    /// The person changed the message from how it stood `before`: what of it is theirs now.
    fn has_the_last_word(&mut self, subject: &str, id: MessageId, before: &Standing) {
        if self.contested.contains(subject) {
            return;
        }
        let after = self.standing(self.store.message(id).unwrap());
        let word = self.said.entry(subject.to_owned()).or_default();
        if after.mailboxes != before.mailboxes {
            word.mailboxes = Some(after.mailboxes);
        }
        if after.seen != before.seen {
            word.seen = Some(after.seen);
        }
        if after.flagged != before.flagged {
            word.flagged = Some(after.flagged);
        }
    }

    fn person_takes_back(&mut self) {
        let Some((undo, subjects)) = self.undo.take() else { return };
        self.logs(format!("the person takes back the last, of {subjects:?}"));
        let before: Vec<(MessageId, Standing)> = undo
            .messages()
            .filter_map(|id| self.store.message(id).map(|message| (id, self.standing(message))))
            .collect();
        self.store.undo(&undo, self.now);
        for (id, before) in before {
            if let Some(message) = self.store.message(id) {
                let subject = message.subject.clone();
                self.has_the_last_word(&subject, id, &before);
            }
        }
    }

    fn other_does(&mut self, dice: &mut Dice) {
        let subject = format!("Note {}", dice.below(self.delivered) + 1);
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
        self.said.remove(&subject);
        self.contested.insert(subject.clone());
        if self.deleted.remove(&subject) {
            self.unsure.insert(subject.clone());
        }
        if deed == Deed::Delete {
            self.unsure.remove(&subject);
            self.deleted.insert(subject);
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
            self.done = Some(done);
        }
    }

    /// What the worker did is taken in.
    fn answers(&mut self) {
        let Some(done) = self.done.take() else { return };
        let turn = self.syncing.finished(&mut self.store, done, self.now);
        self.logs(format!("taken in; next {}", turn.job.as_ref().map_or("nothing".to_owned(), asked)));
        for (call, why) in turn.news.refused {
            self.logs(format!("refused: {call:?}: {why:?}"));
        }
        self.job = turn.job;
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
        self.syncing.lost_worker(&mut self.store, ore_core::ServerError::Garbled("It panicked.".to_owned()), self.now);
    }

    fn passes(&mut self, seconds: i64) {
        self.now += SignedDuration::from_secs(seconds);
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
            self.now = self.now.max(wakes);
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
                Held { subject, name, standing: self.standing(self.store.message(id).unwrap()) }
            })
            .collect();
        here.sort();
        assert_eq!(here, there, "what is here (left) isn't what the server has (right)");
        for n in 1..=self.delivered {
            let subject = format!("Note {n}");
            let copies = there.iter().filter(|held| held.subject == subject).count();
            let expected = usize::from(!self.deleted.contains(&subject));
            let is_unsure = self.unsure.contains(&subject) && copies == 0;
            assert!(copies == expected || is_unsure, "the server has {copies} of {subject}, not {expected}");
        }
        for (subject, word) in &self.said {
            let Some(Held { standing, .. }) = there.iter().find(|held| held.subject == *subject) else { continue };
            assert!(!word.deleted, "{subject} was deleted here for good, and is there still: {}", brief(standing));
            let is_so = word.mailboxes.as_ref().is_none_or(|mailboxes| *mailboxes == standing.mailboxes)
                && word.seen.is_none_or(|seen| seen == standing.seen)
                && word.flagged.is_none_or(|flagged| flagged == standing.flagged);
            assert!(
                is_so,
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
