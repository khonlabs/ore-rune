//! An account kept in step with Gmail while both ends change it, in orders drawn at random: mail
//! arriving, read, filed and deleted on Gmail's page, the person changing it here, what sync asks
//! and what is asked beside it, each answer coming whenever it does. Once all has settled, every
//! message stands here as Gmail has it, each change of the person's that nothing on Gmail's page
//! changed after stands at both, and each message that came was told of once. A run that ends
//! otherwise says the seed it was drawn from and what happened in it.

use std::collections::{BTreeMap, BTreeSet};
use std::mem;
use std::sync::Arc;

use jiff::SignedDuration;
use ore_core::sync::Last;
use ore_core::sync::mail::{Ask, Event, State};
use ore_core::{
    Account, AccountId, Action, ChangeSet, Cursors, Flags, MailIntent, MailStore, MessageId, Organization, Placement,
    Provider, RemoteRef, Scope, SyncScope, ThreadSearch, Timestamp,
};

use crate::dice::Dice;
use crate::gmail::testing::{self, Gmail, message};
use crate::gmail::{GmailSession, categories};
use crate::{Done, Job, Kept, Session, Syncing, run};

const ACCOUNT: AccountId = AccountId(1);

/// How many notes start a conversation, which the rest answer.
const CONVERSATIONS: usize = 5;
/// More messages than a first read lists: what is asked beside sync finds some sync hasn't read.
const PAST_A_FIRST_READ: usize = 215;
/// More messages than Ore lists at once.
const BURST: usize = 60;

/// What a run has besides mail changing at both ends.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Besides {
    /// The person's labels made and removed on Gmail's page.
    Labels,
    /// Mail arriving many at a time, which takes several reads to list.
    Bursts,
    /// Conversations looked up beside sync, Gmail forgetting its history now and then.
    Threads,
    /// Changes the history says nothing of but which message they touched.
    Untold,
    /// Changes the history never says, which only a survey finds.
    Unsaid,
    /// The history showing its records a while after its number has counted them.
    Behind,
    /// Gmail forgetting its history, failing on a message at a time, and leaving one out of its
    /// lists.
    Trouble,
}

impl Besides {
    /// How many of the account's messages change, the oldest: few enough of many that they change
    /// at both ends at once, and that some are found beside sync alone.
    fn changing(self) -> usize {
        match self {
            Self::Labels | Self::Untold | Self::Unsaid | Self::Behind | Self::Trouble => usize::MAX,
            Self::Bursts => 4,
            Self::Threads => 20,
        }
    }
}

/// A worker's one job, and where it is.
enum Worker<J, D> {
    Idle,
    Asked(J),
    Done(D),
}

struct Run {
    gmail: Arc<Gmail>,
    store: MailStore,
    syncing: Syncing,
    session: GmailSession,
    /// The session and worker beside sync's.
    beside: GmailSession,
    worker: Worker<Job, Done>,
    looking_up: Worker<ThreadSearch, (Cursors, Vec<ChangeSet>)>,
    besides: Besides,
    now: Timestamp,
    /// How many messages and labels were made.
    made: usize,
    /// The person's labels there are.
    labels: Vec<String>,
    /// The labels Gmail is to be asked to put on messages for the person, or to take off them, by
    /// the message's id and the label, and whether it is on then: but those changed on Gmail's page
    /// since.
    meant: BTreeMap<(String, String), bool>,
    /// The messages the person deleted for good here.
    deleted: BTreeSet<String>,
    /// The messages that came since the account was first read, and how often each was told of.
    came: BTreeMap<String, usize>,
    /// What happened, in order.
    log: Vec<String>,
    refused: Vec<String>,
}

impl Run {
    /// An account of `count` messages, read as far as Ore reads it by itself.
    fn new(count: usize, besides: Besides) -> Self {
        let gmail = Gmail::new();
        gmail.label("Label_1", "Travel");
        let account = testing::account(&gmail);
        let now = Timestamp::from_second(1_796_600_000).unwrap();
        let mut store = MailStore::new();
        let owner = Account::new(ACCOUNT, Provider::Gmail, "me@gmail.com", "Me");
        store.add_account(owner.with_organization(Organization::Labels), Vec::new()).unwrap();
        let mut run = Self {
            session: account.session(),
            beside: account.session(),
            gmail,
            store,
            syncing: Syncing::new(ACCOUNT, now),
            worker: Worker::Idle,
            looking_up: Worker::Idle,
            besides,
            now,
            made: 0,
            labels: vec!["Label_1".to_owned()],
            meant: BTreeMap::new(),
            deleted: BTreeSet::new(),
            came: BTreeMap::new(),
            log: Vec::new(),
            refused: Vec::new(),
        };
        for n in 0..count {
            run.now += SignedDuration::from_mins(1);
            run.arrive(n % CONVERSATIONS, if n % 3 == 0 { &["INBOX", "UNREAD"] } else { &["INBOX"] });
        }
        run.settle();
        run.came.clear();
        run.now += SignedDuration::from_mins(1);
        run
    }

    /// A message comes in at Gmail under `labels`: the note that starts `conversation`, or an
    /// answer to it.
    fn arrive(&mut self, conversation: usize, labels: &[&str]) {
        let n = self.made;
        self.made += 1;
        let source = message("Ploy <ploy@example.com>", &format!("Note {conversation}"), &format!("n{n}@example.com"));
        let source = if n < CONVERSATIONS {
            source
        } else {
            let answers = format!("In-Reply-To: <n{conversation}@example.com>\r\nContent-Type");
            String::from_utf8(source).unwrap().replacen("Content-Type", &answers, 1).into_bytes()
        };
        let id = self.gmail.put(&source, labels, self.now);
        self.came.insert(id, 0);
    }

    /// Something changes on Gmail's page, which its history may say little of.
    fn change_there(&mut self, dice: &mut Dice) {
        let gmail = self.gmail.clone();
        match self.besides {
            Besides::Untold if dice.below(2) == 0 => {
                self.log.push("there, untold:".to_owned());
                gmail.untold(|_| self.change_at_gmail(dice));
            }
            Besides::Unsaid if dice.below(2) == 0 => {
                self.log.push("there, unsaid:".to_owned());
                gmail.unsaid(|_| self.change_at_gmail(dice));
            }
            _ => self.change_at_gmail(dice),
        }
    }

    fn change_at_gmail(&mut self, dice: &mut Dice) {
        let mut ids = self.gmail.ids();
        ids.truncate(self.besides.changing());
        let id = dice.one_of(&ids);
        match dice.below(12) {
            0 | 1 => {
                self.log.push("there: one arrives".to_owned());
                self.arrive(dice.below(CONVERSATIONS), &["INBOX", "UNREAD"]);
            }
            2 => {
                self.log.push(format!("there: {id} deleted"));
                self.gmail.delete(id);
            }
            3 if self.besides == Besides::Bursts => {
                self.log.push(format!("there: {BURST} arrive"));
                for n in 0..BURST {
                    self.arrive(n % CONVERSATIONS, &["INBOX", "UNREAD"]);
                }
            }
            3 if self.besides == Besides::Labels => {
                self.made += 1;
                let label = format!("Label_{}", self.made);
                self.log.push(format!("there: {label} made, on {id}"));
                self.gmail.label(&label, &label);
                self.gmail.relabel(id, &[&label], &[]);
                self.labels.push(label);
            }
            3 if matches!(self.besides, Besides::Trouble | Besides::Threads) => {
                self.log.push("there: the history forgotten".to_owned());
                self.gmail.forget_history();
            }
            3 if self.besides == Besides::Behind => {
                self.log.push("there: the history falls behind".to_owned());
                self.gmail.let_history_fall_behind();
            }
            4 if self.besides == Besides::Behind => {
                self.log.push("there: the history catches up".to_owned());
                self.gmail.let_history_catch_up();
            }
            4 if self.besides == Besides::Trouble => {
                self.log.push(format!("there: trouble with {id}"));
                self.gmail.fail_on(id);
            }
            6 if self.besides == Besides::Trouble => {
                self.log.push(format!("there: {id} passed over"));
                self.gmail.pass_over(id);
            }
            5 if self.besides == Besides::Trouble => {
                self.log.push("there: trouble with nothing".to_owned());
                self.gmail.heal();
            }
            4 if self.besides == Besides::Labels && !self.labels.is_empty() => {
                let label = self.labels.swap_remove(dice.below(self.labels.len()));
                self.log.push(format!("there: {label} removed"));
                self.gmail.remove_label(&label);
            }
            _ => {
                let marks = ["INBOX", "UNREAD", "STARRED", "IMPORTANT", "TRASH", "CATEGORY_UPDATES"].map(str::to_owned);
                let every: Vec<String> = marks.into_iter().chain(self.labels.iter().cloned()).collect();
                let label = dice.one_of(&every).as_str();
                let carried = self.gmail.labels_of(id).unwrap().iter().any(|carried| carried == label);
                self.meant.remove(&(id.clone(), label.to_owned()));
                let (on, off): (&[&str], &[&str]) = if carried { (&[], &[label]) } else { (&[label], &[]) };
                self.log.push(format!("there: {id} gains {on:?}, loses {off:?}"));
                self.gmail.relabel(id, on, off);
            }
        }
    }

    /// The person changes a message here, and may take it back.
    fn change_here(&mut self, dice: &mut Dice) {
        let Some(message) = self.any(dice) else { return };
        let action = dice
            .one_of(&[
                Action::MarkRead(true),
                Action::MarkRead(false),
                Action::Flag(true),
                Action::Flag(false),
                Action::Archive,
                Action::Trash,
                Action::DeleteForever,
                Action::MoveToInbox,
                Action::MarkImportant(true),
                Action::MarkImportant(false),
            ])
            .clone();
        let name = self.store.server_copy(message).unwrap().reference.as_ref().unwrap().to_string();
        self.log.push(format!("here: {action:?} {name}"));
        let before = self.shown(message);
        let is_deleted = action == Action::DeleteForever;
        if is_deleted {
            // Only what lies in Trash is deleted for good: it is thrown away first.
            self.store.apply(&MailIntent::one(Action::Trash, message), self.now).unwrap();
        }
        let undo = self.store.apply(&MailIntent::one(action, message), self.now).unwrap();
        if is_deleted {
            self.meant.retain(|(id, _), _| *id != name);
            self.deleted.insert(name);
            return;
        }
        if dice.below(7) == 0 {
            self.log.push("here: taken back".to_owned());
            self.store.undo(&undo, self.now);
        }
        let (after, asked) = (self.shown(message), self.asked(message));
        for label in before.symmetric_difference(&after) {
            let (changed, on) = ((name.clone(), label.clone()), after.contains(label));
            // Back to what Gmail has, as far as Ore knows, there is nothing to ask of it. Nor may
            // there be once an answer on its way comes, which says how it stood before.
            if on == asked.contains(label) || !matches!(self.worker, Worker::Idle) {
                self.meant.remove(&changed);
            } else {
                self.meant.insert(changed, on);
            }
        }
    }

    /// The labels `message` shows here.
    fn shown(&self, message: MessageId) -> BTreeSet<String> {
        self.labels_of(&Placement::of(self.store.message(message).unwrap()))
    }

    /// The labels `message` has at Gmail, as far as Ore knows, once what it was asked is done.
    fn asked(&self, message: MessageId) -> BTreeSet<String> {
        let there = self.store.server_copy(message).unwrap().placement();
        let request = self.store.request(message);
        self.labels_of(&request.map_or(there.clone(), |request| request.change.applied_to(&there)))
    }

    /// The labels that place a message so, its flags among them.
    fn labels_of(&self, placement: &Placement) -> BTreeSet<String> {
        let name = |mailbox| self.store.mailbox(mailbox).unwrap().remote.clone().unwrap().to_string();
        let flags = placement.flags;
        let marks = [(!flags.contains(Flags::SEEN), "UNREAD"), (flags.contains(Flags::FLAGGED), "STARRED")];
        let marked = marks.into_iter().filter(|(on, _)| *on).map(|(_, label)| label.to_owned());
        placement.mailboxes.iter().map(|mailbox| name(*mailbox)).chain(marked).collect()
    }

    /// A message here, of those that change.
    fn any(&self, dice: &mut Dice) -> Option<MessageId> {
        let held = self.store.messages_in(Scope::AllMail);
        let held = &held[held.len().saturating_sub(self.besides.changing())..];
        (!held.is_empty()).then(|| *dice.one_of(held))
    }

    /// Sync's worker goes one step on: it is handed what came due, does it, or its answer is taken.
    fn work(&mut self) {
        self.worker = match mem::replace(&mut self.worker, Worker::Idle) {
            Worker::Idle => self.syncing.wake(&mut self.store, self.now).map_or(Worker::Idle, Worker::Asked),
            Worker::Asked(job) => {
                self.log.push(format!("sync: asks {}", asks(&job)));
                Worker::Done(run(&mut self.session, job))
            }
            Worker::Done(done) => {
                self.log.push("sync: takes the answer".to_owned());
                let turn = self.syncing.finished(&mut self.store, done, self.now);
                self.refused.extend(turn.news.refused.iter().map(|(call, why)| format!("{call:?} refused: {why}")));
                // One gone since it came is told of by no one.
                for copy in turn.news.arrived.iter().filter_map(|message| self.store.server_copy(*message)) {
                    *self.came.entry(copy.reference.as_ref().unwrap().to_string()).or_insert(100) += 1;
                }
                turn.job.map_or(Worker::Idle, Worker::Asked)
            }
        };
    }

    /// The watch, or the person, has sync ask what changed, when it isn't at it.
    fn refresh(&mut self, event: Event) {
        if let Worker::Idle = self.worker {
            let job = self.syncing.handle(&mut self.store, event, self.now);
            self.worker = job.map_or(Worker::Idle, Worker::Asked);
        }
    }

    /// The worker beside sync's goes one step on, looking up a conversation.
    fn look_up(&mut self, dice: &mut Dice) {
        self.looking_up = match mem::replace(&mut self.looking_up, Worker::Idle) {
            Worker::Idle => {
                let search = self.any(dice).and_then(|message| self.store.thread_search(message));
                search.map_or(Worker::Idle, |(_, _, search)| Worker::Asked(search))
            }
            Worker::Asked(search) => {
                self.log.push("beside: asks for a conversation".to_owned());
                let found = self.beside.search_thread(&search).unwrap();
                Worker::Done((search.cursors, found))
            }
            Worker::Done((cursors, found)) => {
                let found_ids = found.iter().flat_map(|changes| &changes.upserts).map(|header| &header.reference);
                self.log.push(format!("beside: takes {:?}", found_ids.collect::<Vec<_>>()));
                self.store.take_thread(ACCOUNT, &cursors, found).unwrap();
                Worker::Idle
            }
        };
    }

    /// Lets everything asked be answered, and sync read what is left to read.
    fn settle(&mut self) {
        while !matches!(self.looking_up, Worker::Idle) {
            self.look_up(&mut Dice::of(1));
        }
        // What the first pass finds here to ask, the next sees the answer of.
        for _ in 0..3 {
            self.refresh(Event::Refresh);
            while !self.rests() {
                if let Worker::Idle = self.worker {
                    self.now += SignedDuration::from_secs(6);
                }
                self.work();
            }
        }
    }

    fn rests(&self) -> bool {
        matches!((&self.worker, self.syncing.state()), (Worker::Idle, State::Resting { .. }))
            && self.store.requests_due(ACCOUNT).is_none()
    }

    /// Has Gmail say how all its mail stands, and what differs here read again.
    fn survey(&mut self) {
        let survey = self.beside.survey(&self.store.sync_state(ACCOUNT, &SyncScope::Account)).unwrap().unwrap();
        self.store.doubt_unlike(ACCOUNT, &survey, self.now);
        self.settle();
    }

    /// Where Ore and Gmail differ, or neither has what the person meant, which a history that
    /// leaves changes out may hide from Ore. A message Ore lacks is one, unless there were more than
    /// it reads by itself.
    fn differences(&self) -> Vec<String> {
        let shown = self.shown_labels();
        let mut differ = self.refused.clone();
        let ids = self.gmail.ids();
        for id in &ids {
            let there = self.gmail.labels_of(id).unwrap();
            let Some(message) = self.store.message_named(ACCOUNT, &RemoteRef::new(id.as_str())) else {
                let is_deleted = self.deleted.contains(id) && there.iter().any(|label| label == "TRASH");
                if self.besides != Besides::Threads && !is_deleted {
                    differ.push(format!("{id} isn't here"));
                }
                continue;
            };
            match self.came.get(id) {
                None | Some(1) => {}
                Some(100..) => differ.push(format!("{id} was told of, and was there all along")),
                Some(told) => differ.push(format!("{id} came and was told of {told} times")),
            }
            let sorted_here = self.store.message(message).unwrap().category;
            let here = (self.shown(message), sorted_here);
            let there =
                (there.iter().filter(|label| shown.contains(*label)).cloned().collect(), categories::of(&there));
            if here != there {
                differ.push(format!("{id} is {here:?} here, {there:?} there"));
            }
        }
        for ((id, label), on) in &self.meant {
            // Nothing is left to change of one deleted there before Ore heard.
            let lost = self.gmail.labels_of(id).is_some_and(|carried| carried.contains(label) != *on);
            if lost && self.besides != Besides::Unsaid {
                differ.push(format!("{id} was to have {label} {}", if *on { "on" } else { "off" }));
            }
        }
        let known = self.store.sync_state(ACCOUNT, &SyncScope::Account).known;
        let gone = known.iter().filter(|known| !ids.iter().any(|id| id == known.as_str()));
        differ.extend(gone.map(|gone| format!("{gone} is gone there")));
        if !matches!(self.syncing.state(), State::Resting { last: Last::Synced { skipped, .. }, .. } if skipped.is_empty())
        {
            differ.push(format!("sync ended {:?}", self.syncing.state()));
        }
        differ
    }

    /// The labels a message shows here, of those it carries at Gmail.
    fn shown_labels(&self) -> BTreeSet<String> {
        let own = ["INBOX", "IMPORTANT", "SENT", "DRAFT", "SPAM", "TRASH", "UNREAD", "STARRED"].map(str::to_owned);
        own.into_iter().chain(self.labels.iter().cloned()).collect()
    }
}

fn asks(job: &Job) -> String {
    match job {
        Job::List => "for the mailboxes".to_owned(),
        Job::Perform { calls, .. } => format!("{calls:?}"),
        Job::Reread(references) => format!("again for {references:?}"),
        Job::Sync { .. } => "what changed".to_owned(),
        Job::Older { .. } => "for older mail".to_owned(),
    }
}

/// Plays `runs` runs of an account of `count` messages, each from its own seed.
fn play(runs: u64, count: usize, besides: Besides) {
    for seed in 1..=runs {
        let mut dice = Dice::of(seed);
        let mut run = Run::new(count, besides);
        assert_eq!(run.differences(), [""; 0], "read whole");
        run.log.clear();
        for _ in 0..60 {
            match dice.below(10) {
                0..=2 => run.change_there(&mut dice),
                3 | 4 => run.change_here(&mut dice),
                5 => run.now += SignedDuration::from_secs(1 + i64::try_from(dice.below(6)).unwrap()),
                6 => run.refresh(Event::Asked(Ask::Pushed(SyncScope::Account))),
                7 if besides == Besides::Threads => run.look_up(&mut dice),
                _ => run.work(),
            }
        }
        run.gmail.heal();
        run.settle();
        if besides == Besides::Trouble {
            // Only what was deleted for good here, and taken out of the Trash while no history said
            // so, is left to a survey.
            let mut differ = run.differences();
            differ.retain(|differs| !run.deleted.iter().any(|id| *differs == format!("{id} isn't here")));
            assert_eq!(differ, [""; 0], "seed {seed}:\n{}", run.log.join("\n"));
        }
        if matches!(besides, Besides::Unsaid | Besides::Trouble) {
            run.survey();
        }
        assert_eq!(run.differences(), [""; 0], "seed {seed}:\n{}", run.log.join("\n"));
    }
}

#[test]
fn mail_and_labels_changed_at_both_ends_end_up_as_gmail_has_them() {
    play(200, 12, Besides::Labels);
}

#[test]
fn mail_that_takes_several_reads_to_list_ends_up_as_gmail_has_it() {
    play(40, 12, Besides::Bursts);
}

#[test]
fn mail_found_beside_sync_ends_up_as_gmail_has_it() {
    play(12, PAST_A_FIRST_READ, Besides::Threads);
}

#[test]
fn mail_ends_up_as_gmail_has_it_whatever_trouble_gmail_has_in_between() {
    play(200, 12, Besides::Trouble);
}

#[test]
fn changes_the_history_shows_late_are_read_once_it_does() {
    play(200, 12, Besides::Behind);
}

#[test]
fn changes_the_history_only_hints_at_are_read_as_they_happen() {
    play(200, 12, Besides::Untold);
}

#[test]
fn changes_the_history_never_says_are_found_by_a_survey() {
    play(200, 12, Besides::Unsaid);
}
