//! An account kept in step with Outlook while both ends change it, in orders drawn at random: mail
//! arriving, read, flagged, filed and deleted on other devices, folders made and thrown away there, the
//! person changing it here, what sync asks and what is asked beside it, each answer coming whenever it
//! does. Once all has settled, every message stands here as Outlook has it, each change of the person's
//! that no other device changed after stands at both, and each message that came was told of once. A run
//! that ends otherwise says the seed it was drawn from and what happened in it.

use std::collections::{BTreeMap, BTreeSet};
use std::mem;
use std::sync::Arc;

use jiff::SignedDuration;
use ore_core::sync::Last;
use ore_core::sync::mail::{Ask, Event, State};
use ore_core::{
    Account, AccountId, Action, Call, ChangeSet, Cursors, Directory, Flags, MailIntent, MailStore, MailboxId,
    MailboxRole, Message, MessageId, Placement, Provider, RemoteMailboxId, RemoteRef, Scope, ServerError, Survey,
    SyncScope, ThreadSearch, Timestamp, Work,
};
use ore_net::{FetchError, Method};

use crate::dice::Dice;
use crate::graph::GraphSession;
use crate::graph::testing::{Failure, Graph, account, message};
use crate::{Done, Job, Kept, Session, Syncing, run};

const ACCOUNT: AccountId = AccountId(1);

/// How many notes start a conversation, which the rest answer.
const CONVERSATIONS: usize = 5;
/// More messages than a first read lists: what is asked beside sync finds some sync hasn't read.
const PAST_A_FIRST_READ: usize = 215;
/// More messages than Ore asks for at once.
const BURST: usize = 60;
/// How many messages a page of a round names: few enough that a round takes several.
const ROUND_PAGE: usize = 7;
/// The Archive in what a run says and compares, whatever Outlook calls it by now.
const ARCHIVE: &str = "f-archive";
/// Where mail lies as it comes, and where other devices file it.
const FOLDERS: [&str; 6] = ["f-inbox", "f-archive", "f-deleteditems", "f-junkemail", "f-travel", "f-plans"];

/// What a run has besides mail changing at both ends.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Besides {
    /// Nothing.
    Nothing,
    /// The person's folders made, thrown away with what is in them, put back and deleted for good on
    /// other devices.
    Folders,
    /// No Archive to begin with, for Ore to make; one made on other devices too, and deleted for good
    /// there.
    Archives,
    /// Mail arriving many at a time, which takes several reads to list.
    Bursts,
    /// Conversations looked up beside sync, Graph forgetting its rounds now and then.
    Threads,
    /// Changes no round ever names, which only a survey finds; surveys asked all the while.
    Unsaid,
    /// Graph forgetting its rounds, or having no room for them, failing on a message at a time, turning
    /// requests away, losing its answers on the way, and having no mailbox for the account for a while.
    Trouble,
}

impl Besides {
    /// How many of the account's messages change, the oldest: few enough of many that they change at
    /// both ends at once, and that some are found beside sync alone.
    fn changing(self) -> usize {
        match self {
            Self::Nothing | Self::Folders | Self::Archives | Self::Unsaid | Self::Trouble => usize::MAX,
            Self::Bursts => 4,
            Self::Threads => 20,
        }
    }
}

/// How a message stands: read, flagged, and in which folder.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Standing {
    read: bool,
    flagged: bool,
    folder: String,
}

/// What of a message's standing a change sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Part {
    Read,
    Flagged,
    Folder,
}

impl Standing {
    fn part(&self, part: Part) -> String {
        match part {
            Part::Read => self.read.to_string(),
            Part::Flagged => self.flagged.to_string(),
            Part::Folder => self.folder.clone(),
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
    graph: Arc<Graph>,
    store: MailStore,
    syncing: Syncing,
    session: GraphSession,
    /// The session and workers beside sync's.
    beside: GraphSession,
    worker: Worker<Job, Done>,
    looking_up: Worker<ThreadSearch, (Cursors, Vec<ChangeSet>)>,
    surveying: Worker<(), Survey>,
    besides: Besides,
    now: Timestamp,
    /// How many messages and folders were made.
    made: usize,
    /// The person's folders there are, and those of them that were thrown away.
    folders: BTreeMap<String, bool>,
    /// The Archives there were, deleted for good since.
    archives_gone: BTreeSet<RemoteMailboxId>,
    /// How Outlook is to have a message for the person, but for what other devices changed of it since.
    meant: BTreeMap<(String, Part), String>,
    /// The messages that came since the account was first read, and how often each was told of.
    came: BTreeMap<String, usize>,
    /// What happened, in order.
    log: Vec<String>,
    refused: Vec<String>,
}

impl Run {
    /// An account of `count` messages, read as far as Ore reads it by itself.
    fn new(count: usize, besides: Besides) -> Self {
        let graph = Graph::new();
        graph.page_rounds_by(ROUND_PAGE);
        graph.answer_sparingly();
        graph.folder("f-travel", "Travel", "f-msgfolderroot");
        graph.folder("f-plans", "Plans", "f-travel");
        if besides == Besides::Archives {
            graph.remove_folder(ARCHIVE);
        }
        let outlook = account(&graph);
        let now = Timestamp::from_second(1_796_600_000).unwrap();
        let mut store = MailStore::new();
        let owner = Account::new(ACCOUNT, Provider::Microsoft(Directory::Personal), "me@outlook.com", "Me");
        store.add_account(owner, Vec::new()).unwrap();
        let mut run = Self {
            session: outlook.session(),
            beside: outlook.session(),
            graph,
            store,
            syncing: Syncing::new(ACCOUNT, now),
            worker: Worker::Idle,
            looking_up: Worker::Idle,
            surveying: Worker::Idle,
            besides,
            now,
            made: 0,
            folders: BTreeMap::new(),
            archives_gone: BTreeSet::new(),
            meant: BTreeMap::new(),
            came: BTreeMap::new(),
            log: Vec::new(),
            refused: Vec::new(),
        };
        for n in 0..count {
            run.now += SignedDuration::from_mins(1);
            let id = run.arrive(n % CONVERSATIONS);
            run.graph.set_read(&id, n % 3 != 0);
            let folder = FOLDERS[if n % 4 == 0 { n % FOLDERS.len() } else { 0 }];
            run.graph.move_to(&id, &run.called_there(folder).unwrap_or_else(|| "f-inbox".to_owned()));
        }
        run.settle();
        run.came.clear();
        run.now += SignedDuration::from_mins(1);
        run
    }

    /// A message comes in to the Inbox: the note that starts `conversation`, or an answer to it.
    fn arrive(&mut self, conversation: usize) -> String {
        let n = self.made;
        self.made += 1;
        let source = message("Ploy <ploy@example.com>", &format!("Note {conversation}"), &format!("n{n}@example.com"));
        let source = if n < CONVERSATIONS {
            source
        } else {
            let answers = format!("In-Reply-To: <n{conversation}@example.com>\r\nContent-Type");
            String::from_utf8(source).unwrap().replacen("Content-Type", &answers, 1).into_bytes()
        };
        let id = self.graph.put(&source, "f-inbox", self.now);
        self.came.insert(id.clone(), 0);
        id
    }

    /// A second goes by: Graph says no closer when mail came, so that which came first can be told only
    /// of mail from different seconds.
    fn tick(&mut self) {
        self.now += SignedDuration::from_secs(1);
    }

    /// Something changes on another device, which Graph's rounds may never name.
    fn change_there(&mut self, dice: &mut Dice) {
        if self.besides == Besides::Unsaid && dice.below(2) == 0 {
            self.log.push("there, unsaid:".to_owned());
            let graph = self.graph.clone();
            graph.unsaid(|_| self.change_at_outlook(dice));
        } else {
            self.change_at_outlook(dice);
        }
    }

    fn change_at_outlook(&mut self, dice: &mut Dice) {
        let mut ids = self.graph.ids();
        ids.truncate(self.besides.changing());
        if ids.is_empty() {
            ids.push(self.arrive(0));
        }
        let id = dice.one_of(&ids).clone();
        match dice.below(12) {
            0 | 1 => {
                self.log.push("there: one arrives".to_owned());
                self.tick();
                self.arrive(dice.below(CONVERSATIONS));
            }
            2 => {
                self.log.push(format!("there: {id} deleted"));
                self.graph.delete(&id);
                self.forget(&id);
            }
            3 => {
                self.log.push(format!("there: {id} gone for good"));
                self.graph.purge(&id);
                self.forget(&id);
            }
            4 => self.besides_there(&id, dice),
            5 | 6 => self.toggle(&id, Part::Read),
            7 | 8 => self.toggle(&id, Part::Flagged),
            9 => {
                // Opened from a notice and filed, as on a phone.
                self.toggle(&id, Part::Read);
                self.file_there(&id, dice);
            }
            _ => self.file_there(&id, dice),
        }
    }

    /// One of the things a run has besides mail changing happens, which may be about message `id`.
    fn besides_there(&mut self, id: &str, dice: &mut Dice) {
        match self.besides {
            Besides::Nothing | Besides::Unsaid => self.toggle(id, Part::Flagged),
            Besides::Folders => self.folders_change(dice),
            Besides::Archives => self.archive_changes(),
            Besides::Bursts => {
                self.log.push(format!("there: {BURST} arrive"));
                self.tick();
                for n in 0..BURST {
                    self.arrive(n % CONVERSATIONS);
                }
            }
            Besides::Threads => self.forget_rounds(),
            Besides::Trouble => self.trouble(id, dice),
        }
    }

    fn forget_rounds(&mut self) {
        self.log.push("there: the rounds forgotten".to_owned());
        self.graph.forget_rounds();
    }

    /// Outlook does one of the things it does now and then, which may be about message `id`.
    fn trouble(&mut self, id: &str, dice: &mut Dice) {
        let (what, failure) = match dice.below(7) {
            0 => return self.forget_rounds(),
            1 => {
                let failing = Failure::refusing(500, "ErrorInternalServerError").by(Method::Get);
                (format!("trouble with {id}"), failing.at(&format!("/me/messages/{id}")))
            }
            2 => {
                let throttled = Failure::refusing(429, "ApplicationThrottled").retry_after(1).times(9);
                ("too many at once".to_owned(), throttled)
            }
            3 => {
                let lost = Failure::cut_off(FetchError::Unreachable("connection reset".to_owned()));
                ("an answer lost".to_owned(), lost.times(1).though_done())
            }
            4 => {
                let refused = Failure::refusing(403, "ErrorQuotaExceeded").at("/messages/delta");
                ("no room for its rounds".to_owned(), refused.times(3))
            }
            5 => ("the mailbox moves".to_owned(), Failure::refusing(503, "ErrorMailboxMoveInProgress").times(5)),
            _ => {
                let unserved = Failure::refusing(404, "MailboxNotEnabledForRESTAPI");
                ("no mailbox for the account".to_owned(), unserved.times(1 + dice.below(4)))
            }
        };
        self.log.push(format!("there: {what}"));
        self.graph.fail(failure);
    }

    /// A folder of the person's is made, thrown away whole, put back, or deleted for good.
    fn folders_change(&mut self, dice: &mut Dice) {
        let there: Vec<(String, bool)> = self.folders.clone().into_iter().collect();
        if there.is_empty() || dice.below(3) == 0 {
            self.made += 1;
            let folder = format!("f-new{}", self.made);
            self.log.push(format!("there: {folder} made"));
            self.graph.folder(&folder, &folder, "f-msgfolderroot");
            self.folders.insert(folder, false);
            return;
        }
        let (folder, thrown_away) = dice.one_of(&there).clone();
        if thrown_away && dice.below(2) == 0 {
            self.log.push(format!("there: {folder} deleted for good"));
            for id in self.graph.ids_in(&folder) {
                self.forget(&id);
            }
            self.graph.remove_folder(&folder);
            self.folders.remove(&folder);
            // What was to go there can't.
            self.meant.retain(|_, meant| *meant != folder);
            return;
        }
        let parent = if thrown_away { "f-msgfolderroot" } else { "f-deleteditems" };
        self.log.push(format!("there: {folder} moved to {parent}"));
        self.graph.move_folder(&folder, parent);
        self.folders.insert(folder, !thrown_away);
    }

    /// The Archive is made, or deleted for good with what is in it, once Ore has heard of it: what Ore filed
    /// in one gone before that, only a survey finds.
    fn archive_changes(&mut self) {
        let Some(archive) = self.graph.archive() else {
            self.made += 1;
            let archive = format!("f-made{}", self.made);
            self.log.push(format!("there: an Archive made, {archive}"));
            self.graph.folder(&archive, "Archive", "f-msgfolderroot");
            return;
        };
        if self.store.mailbox_named(ACCOUNT, &RemoteMailboxId::new(archive.as_str())).is_none() {
            return;
        }
        self.log.push(format!("there: the Archive, {archive}, deleted for good"));
        for id in self.graph.ids_in(&archive) {
            self.forget(&id);
        }
        self.graph.remove_folder(&archive);
        // What was on its way there may be turned down for it.
        self.meant.retain(|_, meant| *meant != ARCHIVE);
        self.archives_gone.insert(RemoteMailboxId::new(archive));
    }

    /// What Outlook calls `folder` now; none for an Archive it hasn't.
    fn called_there(&self, folder: &str) -> Option<String> {
        if folder == ARCHIVE { self.graph.archive() } else { Some(folder.to_owned()) }
    }

    /// The folder Outlook has message `id` in, its Archive called [`ARCHIVE`].
    fn folder_there(&self, id: &str) -> Option<String> {
        let folder = self.graph.folder_of(id)?;
        Some(if Some(&folder) == self.graph.archive().as_ref() { ARCHIVE.to_owned() } else { folder })
    }

    fn toggle(&mut self, id: &str, part: Part) {
        let Some((read, flagged)) = self.graph.flags_of(id) else { return };
        let now = match part {
            Part::Read => !read,
            _ => !flagged,
        };
        self.log.push(format!("there: {id} {part:?} {now}"));
        match part {
            Part::Read => self.graph.set_read(id, now),
            _ => self.graph.set_flagged(id, now),
        }
        self.meant.remove(&(id.to_owned(), part));
    }

    fn file_there(&mut self, id: &str, dice: &mut Dice) {
        if self.is_deleted(id) {
            return;
        }
        let folders: Vec<&str> = FOLDERS.into_iter().chain(self.folders.keys().map(String::as_str)).collect();
        let Some(folder) = self.called_there(dice.one_of(&folders)) else { return };
        self.log.push(format!("there: {id} to {folder}"));
        self.graph.move_to(id, &folder);
        self.meant.remove(&(id.to_owned(), Part::Folder));
    }

    /// Message `id` is gone from Outlook: nothing is left to change of it.
    fn forget(&mut self, id: &str) {
        self.meant.retain(|(of, _), _| of != id);
    }

    /// Whether Outlook has message `id` no more, but to recover it.
    fn is_deleted(&self, id: &str) -> bool {
        self.graph.folder_of(id).is_none_or(|folder| folder == "f-recoverableitemsdeletions")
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
                Action::MarkJunk,
                Action::MoveToInbox,
                Action::DeleteForever,
            ])
            .clone();
        // One after another, as an Inbox is cleared: the first makes the Archive the rest go to.
        let archives = self.besides == Besides::Archives && dice.below(2) == 0;
        let action = if archives { Action::Archive } else { action };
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
            self.forget(&name);
            return;
        }
        if dice.below(7) == 0 {
            self.log.push("here: taken back".to_owned());
            self.store.undo(&undo, self.now);
        }
        let (after, asked) = (self.shown(message), self.asked(message));
        let lies_where_ore_has_it = self.folder_there(&name).as_ref() == Some(&asked.folder);
        let archive = self.store.mailbox_with_role(ACCOUNT, MailboxRole::Archive).and_then(|kept| kept.remote.as_ref());
        let goes_nowhere =
            after.folder == ARCHIVE && archive.is_some_and(|archive| self.archives_gone.contains(archive));
        for part in [Part::Read, Part::Flagged, Part::Folder] {
            if before.part(part) == after.part(part) {
                continue;
            }
            let changed = (name.clone(), part);
            // Back to what Outlook has, as far as Ore knows, there is nothing to ask of it. Nor may there be
            // once an answer on its way comes, which says how it stood before.
            let is_asked = after.part(part) != asked.part(part) && matches!(self.worker, Worker::Idle);
            // Filed elsewhere before the person had heard of it, it stays there; and it goes to no Archive that
            // is gone, which Ore has yet to hear.
            if !is_asked || (part == Part::Folder && (!lies_where_ore_has_it || goes_nowhere)) {
                self.meant.remove(&changed);
            } else {
                self.meant.insert(changed, after.part(part));
            }
        }
    }

    /// How `message` shows here.
    fn shown(&self, message: MessageId) -> Standing {
        self.standing(&Placement::of(self.store.message(message).unwrap()))
    }

    /// How Outlook has `message`, as far as Ore knows, once what it was asked is done.
    fn asked(&self, message: MessageId) -> Standing {
        let there = self.store.server_copy(message).unwrap().placement();
        let request = self.store.request(message);
        self.standing(&request.map_or(there.clone(), |request| request.change.applied_to(&there)))
    }

    fn standing(&self, placement: &Placement) -> Standing {
        let called = |mailbox: &MailboxId| match self.store.mailbox(*mailbox).unwrap() {
            mailbox if mailbox.role == MailboxRole::Archive => ARCHIVE.to_owned(),
            mailbox => mailbox.remote.clone().unwrap().to_string(),
        };
        let folders: Vec<String> = placement.mailboxes.iter().map(called).collect();
        let flags = placement.flags;
        Standing {
            read: flags.contains(Flags::SEEN),
            flagged: flags.contains(Flags::FLAGGED),
            folder: folders.join(", "),
        }
    }

    /// A message here, of those that change.
    fn any(&self, dice: &mut Dice) -> Option<MessageId> {
        let mut held = self.held();
        held.sort_by_key(|message| (message.received, message.id));
        held.truncate(self.besides.changing());
        (!held.is_empty()).then(|| dice.one_of(&held).id)
    }

    /// Every message here, whichever folder it is in.
    fn held(&self) -> Vec<&Message> {
        let known = self.store.sync_state(ACCOUNT, &SyncScope::Account).known;
        let named = known.iter().filter_map(|name| self.store.message_named(ACCOUNT, name));
        named.filter_map(|id| self.store.message(id)).collect()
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
                self.log.push(format!("sync: takes {}", takes(&done)));
                let was_there = self.was_there(&done);
                let turn = self.syncing.finished(&mut self.store, done, self.now);
                // A change set naming a folder yet to be listed is refused, and read again.
                let is_taken = |name: &&RemoteRef| self.store.message_named(ACCOUNT, name).is_some();
                for name in was_there.iter().filter(is_taken) {
                    self.came.remove(name.as_str());
                }
                let is_unforeseen = |(call, _): &&(Call, ServerError)| !matches!(&call.work, Work::Change(change) if change.mailboxes().any(|to| self.archives_gone.contains(to)));
                let refused = turn.news.refused.iter().filter(is_unforeseen);
                self.refused.extend(refused.map(|(call, why)| format!("{call:?} refused: {why}")));
                // One gone since it came is told of by no one.
                for copy in turn.news.arrived.iter().filter_map(|message| self.store.server_copy(*message)) {
                    *self.came.entry(copy.reference.as_ref().unwrap().to_string()).or_insert(100) += 1;
                }
                turn.job.map_or(Worker::Idle, Worker::Asked)
            }
        };
    }

    /// What a folder new to Ore holds as it is first read was there already, and what is no newer than that
    /// was put there by hand: no one is told of either.
    fn was_there(&self, done: &Done) -> Vec<RemoteRef> {
        let Done::Synced(Ok(changes)) = done else { return Vec::new() };
        let read = self.store.sync_state(ACCOUNT, &changes.scope).progress;
        let was_there = changes.upserts.iter().filter(|header| !read.is_new(header.received));
        was_there.map(|header| header.reference.clone()).collect()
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

    /// The worker that asks how all the account's mail stands goes one step on.
    fn survey(&mut self) {
        self.surveying = match mem::replace(&mut self.surveying, Worker::Idle) {
            Worker::Idle => Worker::Asked(()),
            Worker::Asked(()) => {
                self.log.push("survey: asks".to_owned());
                let state = self.store.sync_state(ACCOUNT, &SyncScope::Account);
                Worker::Done(self.beside.survey(&state).unwrap().unwrap())
            }
            Worker::Done(survey) => {
                let doubted = self.store.doubt_unlike(ACCOUNT, &survey, self.now);
                self.log.push(format!("survey: doubts {doubted}"));
                Worker::Idle
            }
        };
    }

    /// Lets everything asked be answered, and sync read what is left to read.
    fn settle(&mut self) {
        while !matches!(self.looking_up, Worker::Idle) {
            self.look_up(&mut Dice::of(1));
        }
        while !matches!(self.surveying, Worker::Idle) {
            self.survey();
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

    /// Where Ore and Outlook differ, or neither has what the person meant. A message Ore lacks is one,
    /// unless there were more than it reads by itself.
    fn differences(&self) -> Vec<String> {
        let mut differ = self.refused.clone();
        let ids: Vec<String> = self.graph.ids().into_iter().filter(|id| !self.is_deleted(id)).collect();
        for id in &ids {
            let Some(message) = self.store.message_named(ACCOUNT, &RemoteRef::new(id.as_str())) else {
                if self.besides != Besides::Threads {
                    differ.push(format!("{id} isn't here"));
                }
                continue;
            };
            match self.came.get(id) {
                None | Some(1) => {}
                Some(100..) => differ.push(format!("{id} was told of, and was there all along")),
                Some(told) => differ.push(format!("{id} came and was told of {told} times")),
            }
            let (read, flagged) = self.graph.flags_of(id).unwrap();
            let there = Standing { read, flagged, folder: self.folder_there(id).unwrap() };
            let here = self.shown(message);
            if here != there {
                differ.push(format!("{id} is {here:?} here, {there:?} there"));
            }
            for part in [Part::Read, Part::Flagged, Part::Folder] {
                if let Some(meant) = self.meant.get(&(id.clone(), part))
                    && there.part(part) != *meant
                {
                    differ.push(format!("{id} was to have {part:?} {meant}, and has {}", there.part(part)));
                }
            }
        }
        let known = self.store.sync_state(ACCOUNT, &SyncScope::Account).known;
        let gone = known.iter().filter(|known| !ids.iter().any(|id| id == known.as_str()));
        differ.extend(gone.map(|gone| format!("{gone} is gone there")));
        for (folder, thrown_away) in &self.folders {
            let mailbox = self.store.mailbox_named(ACCOUNT, &RemoteMailboxId::new(folder.as_str()));
            if mailbox.map(|mailbox| mailbox.within.is_some()) != Some(*thrown_away) {
                differ.push(format!("{folder} thrown away: {thrown_away}, and here {mailbox:?}"));
            }
        }
        if !matches!(self.syncing.state(), State::Resting { last: Last::Synced { skipped, .. }, .. } if skipped.is_empty())
        {
            differ.push(format!("sync ended {:?}", self.syncing.state()));
        }
        differ
    }

    /// Whether some of the account's mail shows in All Mail that lies thrown away, or fails to show.
    fn misplaced(&self) -> Vec<String> {
        let all: BTreeSet<MessageId> = self.store.messages_in(Scope::AllMail).iter().copied().collect();
        let is_misplaced = |message: &&Message| all.contains(&message.id) == self.store.discarded(message).is_some();
        self.held().into_iter().filter(is_misplaced).map(|message| format!("{:?} is misplaced", message.id)).collect()
    }
}

fn asks(job: &Job) -> String {
    match job {
        Job::List => "for the folders".to_owned(),
        Job::Perform { calls, .. } => {
            let calls =
                calls.iter().map(|call| format!("{:?} of {:?} from {:?}", call.work, call.references, call.from));
            calls.collect::<Vec<_>>().join("; ")
        }
        Job::Reread(references) => format!("again for {references:?}"),
        Job::Sync { scope, .. } => format!("what changed in {scope:?}"),
        Job::Older { .. } => "for older mail".to_owned(),
    }
}

fn takes(done: &Done) -> String {
    match done {
        Done::Synced(Ok(changes)) => {
            let upserts: Vec<_> = changes.upserts.iter().map(|header| header.reference.as_str()).collect();
            let changed: Vec<_> = changes.changed.iter().map(|(name, _)| name.as_str()).collect();
            format!(
                "{upserts:?}, changed {changed:?}, placed {:?}, gone {:?}, left out {:?}, came {:?}, more {}",
                changes.placements,
                changes.vanished,
                changes.left_out,
                changes.came,
                changes.more()
            )
        }
        Done::Performed(performed) => format!("{:?}", performed.answers.iter().map(|a| &a.reply).collect::<Vec<_>>()),
        Done::Reread(reread) => format!("{:?}", reread.answers),
        Done::Listed(Ok(_)) => "the folders".to_owned(),
        Done::Listed(Err(why)) | Done::Synced(Err(why)) => format!("no answer: {why}"),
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
            match dice.below(11) {
                0..=2 => run.change_there(&mut dice),
                3 | 4 => run.change_here(&mut dice),
                5 => run.now += SignedDuration::from_secs(1 + i64::try_from(dice.below(6)).unwrap()),
                6 => {
                    let folder = run.called_there(dice.one_of(&FOLDERS)).unwrap_or_else(|| "archive".to_owned());
                    run.refresh(Event::Asked(Ask::Pushed(SyncScope::Mailbox(RemoteMailboxId::new(folder)))));
                }
                7 if besides == Besides::Threads => run.look_up(&mut dice),
                7 if besides == Besides::Unsaid => run.survey(),
                8 => run.refresh(Event::Refresh),
                _ => run.work(),
            }
        }
        run.graph.heal();
        run.settle();
        if besides == Besides::Unsaid {
            run.survey();
            run.settle();
        }
        run.log.push("settled".to_owned());
        let mut differ = run.differences();
        differ.extend(run.misplaced());
        assert_eq!(differ, [""; 0], "seed {seed}:\n{}", run.log.join("\n"));
    }
}

#[test]
fn mail_changed_at_both_ends_ends_up_as_outlook_has_it() {
    play(80, 12, Besides::Nothing);
}

#[test]
fn mail_in_folders_made_thrown_away_and_put_back_ends_up_as_outlook_has_it() {
    play(80, 12, Besides::Folders);
}

#[test]
fn mail_in_an_archive_ore_makes_or_finds_ends_up_as_outlook_has_it() {
    play(80, 12, Besides::Archives);
}

#[test]
fn mail_that_takes_several_reads_to_list_ends_up_as_outlook_has_it() {
    play(15, 12, Besides::Bursts);
}

#[test]
fn mail_found_beside_sync_ends_up_as_outlook_has_it() {
    play(6, PAST_A_FIRST_READ, Besides::Threads);
}

#[test]
fn mail_ends_up_as_outlook_has_it_whatever_trouble_outlook_has_in_between() {
    play(80, 12, Besides::Trouble);
}

#[test]
fn changes_no_round_ever_names_are_found_by_a_survey() {
    play(80, 12, Besides::Unsaid);
}
