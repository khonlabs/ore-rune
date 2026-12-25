//! What is under way with files: each open, save and print is a transfer, moved on by
//! [`Transfers::step`], which says what the app does next.
//!
//! The disk writes the file out first ([`Effect::Write`]). A file whose message was never
//! downloaded isn't there to write: the message is asked for from its server ([`Step::Fetching`]),
//! and the disk asked once more when it has come. What can't be had is said with the server's
//! reason. What the window holds already is written out by a thread of its own ([`Effect::Put`]).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ore_core::{MessageId, Platform, filename};
use ore_feature_reader::FileState;

use super::folders::Folders;
use super::write::{Destination, Out};
use super::{FileRef, couldnt};

/// One open, save or print, from the person's asking until it opens or is where they chose.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct TransferId(u64);

impl fmt::Display for TransferId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// The files of one Save All, which ends once each is saved or couldn't be.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct BatchId(u64);

/// A file's place among those of one Save All.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Place {
    batch: BatchId,
    index: usize,
}

/// Why messages couldn't be downloaded, each with what to tell the person.
pub(crate) type Failed = BTreeMap<MessageId, String>;

struct Transfer {
    what: What,
    /// What messages about it call it: the file's name on disk, or the subject of what it prints.
    name: String,
    goal: Goal,
    step: Step,
}

/// What a transfer writes.
#[derive(Clone, Debug, PartialEq, Eq)]
enum What {
    /// A message's file.
    File(FileRef),
    /// The page that prints these messages, oldest first.
    Page(Vec<MessageId>),
    /// Bytes the window holds: a message's source, or a file attached to one being written.
    Held(Arc<[u8]>),
}

/// What it is written for.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Goal {
    /// The system opens it.
    Open,
    /// The person has it where they chose; `among` those saved with it, if any.
    Save { to: Destination, among: Option<Place> },
}

/// How far a transfer has come.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Step {
    /// It is written out, from what is on this computer.
    Writing,
    /// Not all of it was here. The messages `awaited` are on their way from their servers; those in
    /// `failed` couldn't be had.
    Fetching { awaited: BTreeSet<MessageId>, failed: Failed },
    /// What could be had has come, and the disk writes it out again.
    Rewriting { failed: Failed },
    /// It is written, and on its way to where the person chose.
    Placing,
}

/// The files of a Save All still under way, and what became of the others.
struct Batch {
    left: usize,
    /// The name of each that couldn't be saved, and why, by its index: they end in any order.
    failed: BTreeMap<usize, (String, String)>,
}

/// What moves a transfer on.
#[derive(Debug)]
pub(crate) enum Event {
    /// The person asked to open `file`, named `name` on disk.
    Open { file: FileRef, name: String },
    /// The person asked to print `messages`, a conversation about `subject`, oldest first.
    Print { subject: String, messages: Vec<MessageId> },
    /// The person chose where to save `file`, named `name` on disk.
    Save { file: FileRef, name: String, to: Destination },
    /// The person chose `folder` to save `files` in, each with its name on disk.
    SaveAll { files: Vec<(FileRef, String)>, folder: PathBuf },
    /// The person asked to open `data`, a file attached to a message they are writing, named `name`
    /// on disk.
    OpenHeld { name: String, data: Arc<[u8]> },
    /// The person chose where to save `data`, a message's source named `name`.
    SaveHeld { name: String, data: Arc<[u8]>, to: Destination },
    /// What writing a transfer's file out came to.
    Written(TransferId, Result<Written, String>),
    /// `message` was downloaded, for whatever waits for it, or why it couldn't be.
    Fetched { message: MessageId, came: Result<(), String> },
    /// A saved file is where the person chose, or couldn't be put there.
    Placed(TransferId, Result<(), String>),
}

/// What writing a file out came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Written {
    /// It is written, here.
    At(PathBuf),
    /// Nothing is: these messages, which hold it, aren't on this computer whole.
    Without(Vec<MessageId>),
}

impl Written {
    /// This, each message called as `now` calls it.
    pub(crate) fn renamed(self, now: impl Fn(MessageId) -> MessageId) -> Self {
        match self {
            Self::At(path) => Self::At(path),
            Self::Without(messages) => Self::Without(messages.into_iter().map(now).collect()),
        }
    }
}

/// What a step asks of the app.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Effect {
    /// Have the disk write `file` out to `out`, answering for `id`.
    Write { id: TransferId, file: FileRef, out: Out },
    /// Have the disk write the page that prints `messages` out to `out`, answering for `id`. Those
    /// in `failed` say on it why they aren't there whole.
    WritePage { id: TransferId, messages: Vec<MessageId>, failed: Failed, out: Out },
    /// Have `message` downloaded, answering as [`Event::Fetched`].
    Fetch(MessageId),
    /// Have the system open the file at `path`, named `name`.
    Open { path: PathBuf, name: String },
    /// As [`Effect::Open`], of what had to come from the server first: the person may have gone
    /// elsewhere than `messages` meanwhile.
    OpenLate { path: PathBuf, name: String, messages: Vec<MessageId> },
    /// Have a thread write `data` out to `out`, answering for `id` as the disk does.
    Put { id: TransferId, data: Arc<[u8]>, out: Out },
    /// Put the file written at `from` at `to`, answering for `id`.
    Place { id: TransferId, from: PathBuf, to: Destination },
    /// Tell the person what went wrong, in a sentence.
    Tell(String),
}

/// The transfers under way.
pub(crate) struct Transfers {
    /// Where files are written; `None` when the system gave Ore no folder of the person's.
    folders: Option<Folders>,
    next: u64,
    live: BTreeMap<TransferId, Transfer>,
    batches: BTreeMap<BatchId, Batch>,
}

/// Why a file can't be written anywhere.
const NO_FOLDER: &str = "Ore found no folder of yours to write it to";

/// Why a file isn't here though its message was downloaded for it.
const NOT_SENT: &str = "its server didn’t send it";

impl Transfers {
    pub(crate) fn new(folders: Option<Folders>) -> Self {
        Self { folders, next: 0, live: BTreeMap::new(), batches: BTreeMap::new() }
    }

    pub(crate) fn step(&mut self, event: Event) -> Vec<Effect> {
        match event {
            Event::Open { file, name } => self.open(What::File(file), name),
            Event::OpenHeld { name, data } => self.open(What::Held(data), name),
            Event::Print { subject, messages } => self.open(What::Page(messages), subject),
            // A file being saved twice, to two places, is two saves.
            Event::Save { file, name, to } => self.start(What::File(file), name, Goal::Save { to, among: None }),
            Event::SaveAll { files, folder } => self.save_all(files, &folder),
            Event::SaveHeld { name, data, to } => self.start(What::Held(data), name, Goal::Save { to, among: None }),
            Event::Written(id, written) => self.written(id, written),
            Event::Fetched { message, came } => self.fetched(message, &came),
            Event::Placed(id, placed) => match self.live.remove(&id) {
                Some(transfer) => self.end(transfer, placed),
                None => Vec::new(),
            },
        }
    }

    /// Calls each message something is under way with as `now` calls it: one that gave way to another
    /// is that one from then on (`MailStore::goes_on_as`), which comes from its server in its place.
    pub(crate) fn rename(&mut self, now: impl Fn(MessageId) -> MessageId) {
        for transfer in self.live.values_mut() {
            match &mut transfer.what {
                What::File(file) => file.message = now(file.message),
                What::Page(messages) => messages.iter_mut().for_each(|message| *message = now(*message)),
                What::Held(_) => {}
            }
            let failed = match &mut transfer.step {
                Step::Fetching { awaited, failed } => {
                    *awaited = std::mem::take(awaited).into_iter().map(&now).collect();
                    failed
                }
                Step::Rewriting { failed } => failed,
                Step::Writing | Step::Placing => continue,
            };
            *failed = std::mem::take(failed).into_iter().map(|(message, why)| (now(message), why)).collect();
        }
    }

    /// What is under way with `message`'s file `part`, which its tile shows. An open the disk has
    /// yet to write is over in a moment, and shows nothing.
    pub(crate) fn state(&self, message: MessageId, part: &str) -> FileState {
        let file = FileRef::new(message, part);
        let is_under_way = |what| self.showing().any(|(of, state)| *of == file && state == what);
        // A save before an open: its Save button is about it alone.
        [FileState::Saving, FileState::Opening].into_iter().find(|&what| is_under_way(what)).unwrap_or_default()
    }

    /// The files whose tiles show something under way, each with what: when it changes, they do.
    pub(crate) fn shown(&self) -> Vec<(FileRef, FileState)> {
        self.showing().map(|(file, state)| (file.clone(), state)).collect()
    }

    fn showing(&self) -> impl Iterator<Item = (&FileRef, FileState)> {
        self.live.values().filter_map(|transfer| match (&transfer.what, &transfer.goal, &transfer.step) {
            (What::File(_), Goal::Open, Step::Writing) => None,
            (What::File(file), Goal::Open, _) => Some((file, FileState::Opening)),
            (What::File(file), Goal::Save { .. }, _) => Some((file, FileState::Saving)),
            (What::Page(_) | What::Held(_), ..) => None,
        })
    }

    /// The names of the files being saved.
    pub(crate) fn saving(&self) -> impl Iterator<Item = &str> {
        self.live.values().filter(|transfer| transfer.is_save()).map(|transfer| transfer.name.as_str())
    }

    /// Whether the disk is writing out a file the person saves.
    pub(super) fn saves_wait_for_disk(&self) -> bool {
        self.live.values().any(|transfer| transfer.is_save() && transfer.is_being_written() && !transfer.is_held())
    }

    /// Whether a thread of a save's own is writing its file out, or putting it where the person
    /// chose.
    pub(super) fn saves_wait_for_threads(&self) -> bool {
        let held = |transfer: &Transfer| transfer.is_save() && transfer.is_being_written() && transfer.is_held();
        self.live.values().any(|transfer| transfer.step == Step::Placing || held(transfer))
    }

    /// Whether no file is opening or being saved.
    pub(crate) fn is_idle(&self) -> bool {
        self.live.is_empty()
    }

    /// Where the save dialog opens.
    pub(crate) fn downloads(&self) -> Option<PathBuf> {
        self.folders.as_ref().and_then(Folders::downloads).map(PathBuf::from)
    }

    /// Opens `what`: once, while it is opening already.
    fn open(&mut self, what: What, name: String) -> Vec<Effect> {
        let is_opening = self.live.values().any(|transfer| !transfer.is_save() && transfer.what == what);
        if is_opening { Vec::new() } else { self.start(what, name, Goal::Open) }
    }

    fn start(&mut self, what: What, name: String, goal: Goal) -> Vec<Effect> {
        let id = self.next_id();
        let transfer = Transfer { what, name, goal, step: Step::Writing };
        self.write(id, transfer, Failed::new())
    }

    /// Saves each of `files` in `folder`, those that share a name numbered in the order given.
    fn save_all(&mut self, files: Vec<(FileRef, String)>, folder: &Path) -> Vec<Effect> {
        let batch = BatchId(self.next);
        self.batches.insert(batch, Batch { left: files.len(), failed: BTreeMap::new() });
        let mut named: BTreeMap<String, usize> = BTreeMap::new();
        let mut effects = Vec::new();
        for (index, (file, name)) in files.into_iter().enumerate() {
            let nth = named.entry(name.clone()).or_default();
            *nth += 1;
            let to = Destination::Folder { folder: folder.to_owned(), name: name.clone(), nth: *nth };
            effects.extend(self.start(What::File(file), name, Goal::Save { to, among: Some(Place { batch, index }) }));
        }
        effects
    }

    fn next_id(&mut self) -> TransferId {
        let id = TransferId(self.next);
        self.next += 1;
        id
    }

    /// Has `transfer` written out as it now stands, with why the messages in `failed` can't be had.
    fn write(&mut self, id: TransferId, transfer: Transfer, failed: Failed) -> Vec<Effect> {
        let Some(folders) = &self.folders else { return self.end(transfer, Err(NO_FOLDER.to_owned())) };
        let name = transfer.name.clone();
        let out = match (&transfer.goal, &transfer.what) {
            (Goal::Save { .. }, _) => Out::Passing(folders.on_its_way(id)),
            (Goal::Open, What::File(file)) => Out::Copy { folder: folders.copies_of(file), name },
            (Goal::Open, What::Held(_)) => Out::Copy { folder: folders.copies_named(&name), name },
            (Goal::Open, What::Page(_)) => {
                let name = filename::on_disk(&format!("{name}.html"), Platform::current());
                Out::Copy { folder: folders.page_of(id), name }
            }
        };
        let effect = match &transfer.what {
            What::File(file) => Effect::Write { id, file: file.clone(), out },
            What::Page(messages) => Effect::WritePage { id, messages: messages.clone(), failed, out },
            What::Held(data) => Effect::Put { id, data: data.clone(), out },
        };
        self.live.insert(id, transfer);
        vec![effect]
    }

    /// Transfer `id`'s file is written out, or couldn't be. One the disk hadn't the bytes of is
    /// fetched, once.
    fn written(&mut self, id: TransferId, written: Result<Written, String>) -> Vec<Effect> {
        let Some(transfer) = self.live.remove(&id) else { return Vec::new() };
        let fetched = match &transfer.step {
            Step::Writing => None,
            Step::Rewriting { failed } => Some(failed.clone()),
            // Nothing of these is being written.
            Step::Fetching { .. } | Step::Placing => {
                self.live.insert(id, transfer);
                return Vec::new();
            }
        };
        match (written, fetched) {
            (Ok(Written::At(path)), fetched) => self.hand_on(id, transfer, path, fetched.is_some()),
            (Ok(Written::Without(missing)), None) => self.fetch(id, transfer, missing),
            (Ok(Written::Without(missing)), Some(mut failed)) => {
                failed.extend(missing.into_iter().map(|message| (message, NOT_SENT.to_owned())));
                self.rewrite(id, transfer, failed)
            }
            (Err(why), _) => self.end(transfer, Err(why)),
        }
    }

    /// `transfer`'s file is written at `path`: it opens, or goes where the person chose. `late` is
    /// one that had to be fetched first.
    fn hand_on(&mut self, id: TransferId, transfer: Transfer, path: PathBuf, late: bool) -> Vec<Effect> {
        match transfer.goal.clone() {
            Goal::Save { to, .. } => {
                self.live.insert(id, Transfer { step: Step::Placing, ..transfer });
                vec![Effect::Place { id, from: path, to }]
            }
            Goal::Open if late => {
                let messages = transfer.what.messages();
                vec![Effect::OpenLate { path, name: transfer.name, messages }]
            }
            Goal::Open => vec![Effect::Open { path, name: transfer.name }],
        }
    }

    /// Has the messages `missing` downloaded for `transfer`.
    fn fetch(&mut self, id: TransferId, transfer: Transfer, missing: Vec<MessageId>) -> Vec<Effect> {
        let effects = missing.iter().copied().map(Effect::Fetch).collect();
        let step = Step::Fetching { awaited: missing.into_iter().collect(), failed: Failed::new() };
        self.live.insert(id, Transfer { step, ..transfer });
        effects
    }

    /// `message` came, or couldn't be had: every transfer that waited for it alone goes on.
    fn fetched(&mut self, message: MessageId, came: &Result<(), String>) -> Vec<Effect> {
        let mut ready = Vec::new();
        for (&id, transfer) in &mut self.live {
            let Step::Fetching { awaited, failed } = &mut transfer.step else { continue };
            if awaited.remove(&message) {
                if let Err(why) = came {
                    failed.insert(message, why.clone());
                }
                if awaited.is_empty() {
                    ready.push(id);
                }
            }
        }
        let mut effects = Vec::new();
        for id in ready {
            let Some(transfer) = self.live.remove(&id) else { continue };
            let Step::Fetching { failed, .. } = &transfer.step else { continue };
            let failed = failed.clone();
            effects.extend(self.rewrite(id, transfer, failed));
        }
        effects
    }

    /// Has the disk write `transfer` out again, unless all it is made of is among the `failed`:
    /// then it ends, with the first reason.
    fn rewrite(&mut self, id: TransferId, mut transfer: Transfer, failed: Failed) -> Vec<Effect> {
        if transfer.what.messages().iter().all(|message| failed.contains_key(message)) {
            let why = failed.into_values().next().unwrap_or_else(|| NOT_SENT.to_owned());
            return self.end(transfer, Err(why));
        }
        transfer.step = Step::Rewriting { failed: failed.clone() };
        self.write(id, transfer, failed)
    }

    /// `transfer` is over. What went wrong is said at once, or, of a file saved with others, once
    /// the last of them is over.
    fn end(&mut self, transfer: Transfer, came: Result<(), String>) -> Vec<Effect> {
        let doing = transfer.doing();
        let Place { batch, index } = match transfer.goal {
            Goal::Save { among: Some(place), .. } => place,
            Goal::Save { among: None, .. } | Goal::Open => {
                let told = came.err().map(|why| Effect::Tell(couldnt(doing, &[transfer.name], &why)));
                return told.into_iter().collect();
            }
        };
        let Some(rest) = self.batches.get_mut(&batch) else { return Vec::new() };
        rest.left -= 1;
        if let Err(why) = came {
            rest.failed.insert(index, (transfer.name, why));
        }
        if rest.left > 0 {
            return Vec::new();
        }
        let failed = self.batches.remove(&batch).map(|over| over.failed).unwrap_or_default();
        if failed.is_empty() {
            return Vec::new();
        }
        let mut by_why: Vec<(String, Vec<String>)> = Vec::new();
        for (name, why) in failed.into_values() {
            match by_why.iter_mut().find(|(known, _)| *known == why) {
                Some((_, names)) => names.push(name),
                None => by_why.push((why, vec![name])),
            }
        }
        let said: Vec<String> = by_why.iter().map(|(why, names)| couldnt(doing, names, why)).collect();
        vec![Effect::Tell(said.join(" "))]
    }
}

impl Transfer {
    fn is_save(&self) -> bool {
        matches!(self.goal, Goal::Save { .. })
    }

    fn is_being_written(&self) -> bool {
        matches!(self.step, Step::Writing | Step::Rewriting { .. })
    }

    /// Whether the window holds what it writes.
    fn is_held(&self) -> bool {
        matches!(self.what, What::Held(_))
    }

    /// What it does, as a message about it says.
    fn doing(&self) -> &'static str {
        match (&self.goal, &self.what) {
            (Goal::Save { .. }, _) => "save",
            (Goal::Open, What::Page(_)) => "print",
            (Goal::Open, What::File(_) | What::Held(_)) => "open",
        }
    }
}

impl What {
    /// The messages it is made of.
    fn messages(&self) -> Vec<MessageId> {
        match self {
            Self::File(file) => vec![file.message],
            Self::Page(messages) => messages.clone(),
            Self::Held(_) => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests;
