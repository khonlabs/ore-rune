//! The files attached to mail, opened and saved. Their bytes are in the mail file, or in a save
//! still on its way there, where only the disk thread reads them: opening or saving a file starts
//! with the disk writing it out ([`Effect::Write`]).
//!
//! Opening writes a copy into Ore's folder of opened files, a folder for each file
//! (`<message>-<part>/<name>`), and has the system open it. Opening it again replaces the copy,
//! so a file has one however often it is opened. Ore empties the folder as it starts: a copy is
//! for looking at, and Save… is how a file is kept.
//!
//! Saving asks where first, so the dialog comes up at once. The disk writes the file out into
//! Ore's folder of files being saved, and a thread of the save's own moves it where the person
//! chose: a copy onto another disk or a network share takes seconds, or hangs while a share
//! doesn't answer, and mustn't hold up the thread that keeps the mail.
//!
//! Every file written carries the system's mark for files that came from elsewhere
//! ([`quarantine`]), so the system checks what opening it does.
//!
//! Printing a conversation is an open too: the disk writes the page that prints it
//! ([`ore_mime::printout`]) into a folder of its own among the opened files, and the system opens
//! it in the person's browser, which prints it.
//!
//! Each open and save is a transfer, moved on by [`Transfers::step`]; [`Files`] runs the moves, and
//! the window starts them with `App::open_file`, `App::save_file` and `App::print`.

mod quarantine;
mod write;

use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};

use ore_core::{Address, Message, MessageId, OutgoingAttachment, Platform, filename};
use ore_feature_reader::{self as reader, FileState};
use ore_mime::printout::{Printed, Printout};
use ore_ui::format;
use rune::dirs::AppDirs;
use rune::{FileDialogOptions, OpenPathError, Tx};

pub(crate) use write::{empty, write_whole};

use super::App;
use super::wake::Wake;

/// One of a message's files.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct FileRef {
    pub(crate) message: MessageId,
    pub(crate) part: String,
}

impl FileRef {
    pub(crate) fn new(message: MessageId, part: &str) -> Self {
        Self { message, part: part.to_owned() }
    }
}

/// Where Ore writes the files it opens and saves, and where a save starts looking.
#[derive(Clone, Debug)]
pub(crate) struct Folders {
    /// The copies opened files open from.
    opened: PathBuf,
    /// Files being saved, until they are moved where the person chose.
    saving: PathBuf,
    /// Where the save dialog opens: the person's downloads, when the system has them.
    downloads: Option<PathBuf>,
}

impl Folders {
    /// The folders in Ore's cache, files the system may delete when it needs the room.
    pub(crate) fn of(dirs: &AppDirs) -> Self {
        let files = dirs.cache().join("Files");
        Self {
            opened: files.join("Opened"),
            saving: files.join("Saving"),
            downloads: dirs.downloads().map(Path::to_path_buf),
        }
    }

    /// The folders Ore writes files into, which hold only what this run wrote: an earlier run's
    /// files are gone once Ore starts.
    pub(crate) fn written(&self) -> Vec<PathBuf> {
        vec![self.opened.clone(), self.saving.clone()]
    }
}

/// One open or save, from the person's asking until the file opens or is where they chose.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct TransferId(u64);

struct Transfer {
    /// What it writes.
    of: Of,
    /// The file's name on disk, which messages about it give.
    name: String,
    step: Step,
}

/// What a transfer writes.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Of {
    /// A message's file.
    File(FileRef),
    /// The page that prints a conversation.
    Printout,
    /// A message's source, as an `.eml` file.
    Message,
    /// A file attached to a message being written.
    Attached,
}

impl Of {
    /// Whether it is `file`.
    fn is(&self, file: &FileRef) -> bool {
        matches!(self, Self::File(of) if of == file)
    }
}

/// How far a transfer has come.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Step {
    /// The disk writes the file out to `copy`, which opens once it is written.
    Opening { copy: PathBuf },
    /// The disk writes the file out to `written`, which moves to `to` once it is.
    Writing { written: PathBuf, to: PathBuf },
    /// The written file is on its way to where the person chose.
    Moving,
}

impl Step {
    /// Whether the transfer saves the file, rather than opens it.
    fn saves(&self) -> bool {
        match self {
            Self::Opening { .. } => false,
            Self::Writing { .. } | Self::Moving => true,
        }
    }

    /// What the transfer does, as a message about it says it.
    fn doing(&self) -> &'static str {
        if self.saves() { "save" } else { "open" }
    }
}

/// What moves a transfer on.
#[derive(Debug)]
pub(crate) enum Event {
    /// The person asked to open `file`, named `name` on disk.
    Open { file: FileRef, name: String },
    /// The person asked to open `data`, a file named `name` attached to a message they are writing: it is
    /// here already, so its copy is written straight away.
    Show { name: String, data: Arc<[u8]> },
    /// The person asked to print `printout`, of `messages`, oldest first.
    Print { printout: Box<Printout>, messages: Vec<MessageId> },
    /// The person chose `to` to save `data`, a message's source named `name`, to: it is here
    /// already, so it goes straight there.
    Put { name: String, data: Arc<[u8]>, to: PathBuf },
    /// The person chose `to` to save `file`, named `name` on disk, to.
    Save { file: FileRef, name: String, to: PathBuf },
    /// The disk wrote a transfer's file out; false when the file isn't on this computer.
    Written(TransferId, Result<bool, String>),
    /// A saved file is where the person chose, or couldn't be put there.
    Moved(TransferId, Result<(), String>),
}

/// What a step asks of the app.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Effect {
    None,
    /// Have the disk write `file` out to `to`, answering for `id`.
    Write {
        id: TransferId,
        file: FileRef,
        to: PathBuf,
    },
    /// Have the disk write the page that prints `printout`, of `messages`, out to `to`, answering
    /// for `id`.
    Print {
        id: TransferId,
        printout: Box<Printout>,
        messages: Vec<MessageId>,
        to: PathBuf,
    },
    /// Have the system open the copy at `path` of the file named `name`.
    Open {
        path: PathBuf,
        name: String,
    },
    /// Write `data` to `to`, answering for `id` as a move does.
    Put {
        id: TransferId,
        data: Arc<[u8]>,
        to: PathBuf,
    },
    /// Move the file written at `from` to `to`, answering for `id`.
    Move {
        id: TransferId,
        from: PathBuf,
        to: PathBuf,
    },
    /// Tell the person what went wrong, in a sentence.
    Tell(String),
}

/// The transfers under way.
pub(crate) struct Transfers {
    /// Where files are written; `None` when the system gave Ore no folder of the person's.
    folders: Option<Folders>,
    next: u64,
    live: BTreeMap<TransferId, Transfer>,
}

impl Transfers {
    pub(crate) fn new(folders: Option<Folders>) -> Self {
        Self { folders, next: 0, live: BTreeMap::new() }
    }

    pub(crate) fn step(&mut self, event: Event) -> Effect {
        match event {
            Event::Open { file, name } => self.open(file, name),
            Event::Show { name, data } => self.show(name, data),
            Event::Print { printout, messages } => self.print(printout, messages),
            Event::Save { file, name, to } => self.save(file, name, to),
            Event::Put { name, data, to } => {
                let id = self.next_id();
                self.live.insert(id, Transfer { of: Of::Message, name, step: Step::Moving });
                Effect::Put { id, data, to }
            }
            Event::Written(id, written) => self.written(id, written),
            Event::Moved(id, moved) => match (self.live.remove(&id), moved) {
                (Some(transfer), Err(why)) => Effect::Tell(couldnt(transfer.step.doing(), &transfer.name, &why)),
                (Some(Transfer { name, step: Step::Opening { copy }, .. }), Ok(())) => {
                    Effect::Open { path: copy, name }
                }
                (Some(_), Ok(())) | (None, _) => Effect::None,
            },
        }
    }

    /// What is under way with `message`'s file `part`, which its chip shows. An open the disk has
    /// yet to write is over in a moment, and shows nothing.
    pub(crate) fn state(&self, message: MessageId, part: &str) -> FileState {
        let file = FileRef::new(message, part);
        let saves = self.live.values().any(|transfer| transfer.of.is(&file) && transfer.step.saves());
        if saves { FileState::Saving } else { FileState::Idle }
    }

    /// How many files are being saved: when it changes, a Save button does.
    pub(crate) fn saving(&self) -> usize {
        self.live.values().filter(|transfer| transfer.step.saves()).count()
    }

    /// Whether no file is opening or being saved.
    pub(crate) fn is_idle(&self) -> bool {
        self.live.is_empty()
    }

    /// Where the save dialog opens.
    pub(crate) fn downloads(&self) -> Option<PathBuf> {
        self.folders.as_ref().and_then(|folders| folders.downloads.clone())
    }

    /// Opening `file`: a file that is opening already opens once.
    fn open(&mut self, file: FileRef, name: String) -> Effect {
        let opening = |transfer: &Transfer| transfer.of.is(&file) && matches!(transfer.step, Step::Opening { .. });
        if self.live.values().any(opening) {
            return Effect::None;
        }
        let Some(folders) = &self.folders else { return Effect::Tell(couldnt("open", &name, NO_FOLDER)) };
        // The part is the provider's to name: it is made a name the file system takes.
        let folder = filename::on_disk(&format!("{}-{}", file.message.0, file.part), Platform::current());
        let copy = folders.opened.join(folder).join(&name);
        let id = self.next_id();
        self.start(id, file, name, Step::Opening { copy: copy.clone() }, copy)
    }

    /// Opening `data`, a file attached to a message being written, from a copy in a folder of its own.
    fn show(&mut self, name: String, data: Arc<[u8]>) -> Effect {
        let name = filename::on_disk(&name, Platform::current());
        let Some(opened) = self.folders.as_ref().map(|folders| folders.opened.clone()) else {
            return Effect::Tell(couldnt("open", &name, NO_FOLDER));
        };
        let id = self.next_id();
        let copy = opened.join(format!("attached-{}", id.0)).join(&name);
        self.live.insert(id, Transfer { of: Of::Attached, name, step: Step::Opening { copy: copy.clone() } });
        Effect::Put { id, data, to: copy }
    }

    /// Printing `printout`: its page, named for its subject, written into a folder of its own,
    /// then opened.
    fn print(&mut self, printout: Box<Printout>, messages: Vec<MessageId>) -> Effect {
        let subject = printout.subject.trim();
        let subject = if subject.is_empty() { "Conversation" } else { subject };
        let name = filename::on_disk(&format!("{subject}.html"), Platform::current());
        let Some(opened) = self.folders.as_ref().map(|folders| folders.opened.clone()) else {
            return Effect::Tell(couldnt("print", &name, NO_FOLDER));
        };
        let id = self.next_id();
        let copy = opened.join(format!("print-{}", id.0)).join(&name);
        self.live.insert(id, Transfer { of: Of::Printout, name, step: Step::Opening { copy: copy.clone() } });
        Effect::Print { id, printout, messages, to: copy }
    }

    /// Saving `file` to `to`. The dialog asked about replacing what is there; a file being saved
    /// twice, to two places, is two saves.
    fn save(&mut self, file: FileRef, name: String, to: PathBuf) -> Effect {
        let Some(saving) = self.folders.as_ref().map(|folders| folders.saving.clone()) else {
            return Effect::Tell(couldnt("save", &name, NO_FOLDER));
        };
        let id = self.next_id();
        // Named for the transfer: two saves never write the same file.
        let written = saving.join(id.0.to_string());
        self.start(id, file, name, Step::Writing { written: written.clone(), to }, written)
    }

    fn next_id(&mut self) -> TransferId {
        let id = TransferId(self.next);
        self.next += 1;
        id
    }

    /// Starts transfer `id` of `file` at `step`, the disk writing it out to `to`.
    fn start(&mut self, id: TransferId, file: FileRef, name: String, step: Step, to: PathBuf) -> Effect {
        self.live.insert(id, Transfer { of: Of::File(file.clone()), name, step });
        Effect::Write { id, file, to }
    }

    fn written(&mut self, id: TransferId, written: Result<bool, String>) -> Effect {
        let Some(Transfer { of, name, step }) = self.live.remove(&id) else { return Effect::None };
        let doing = if of == Of::Printout { "print" } else { step.doing() };
        match (step, written) {
            (Step::Opening { copy }, Ok(true)) => Effect::Open { path: copy, name },
            (Step::Writing { written, to }, Ok(true)) => {
                self.live.insert(id, Transfer { of, name, step: Step::Moving });
                Effect::Move { id, from: written, to }
            }
            // The disk doesn't write a file twice.
            (Step::Moving, _) => {
                self.live.insert(id, Transfer { of, name, step: Step::Moving });
                Effect::None
            }
            (_, Ok(false)) => Effect::Tell(couldnt(doing, &name, "it isn’t on this computer")),
            (_, Err(why)) => Effect::Tell(couldnt(doing, &name, &why)),
        }
    }
}

/// Why a file can't be written anywhere.
const NO_FOLDER: &str = "Ore found no folder of yours to write it to";

fn couldnt(doing: &str, name: &str, why: &str) -> String {
    format!("Couldn’t {doing} “{name}”: {why}.")
}

/// The transfers, and the threads that move saved files where the person chose.
pub(crate) struct Files {
    transfers: Transfers,
    moves: Sender<Event>,
    moved: Receiver<Event>,
    wake: Wake,
}

impl Files {
    pub(crate) fn new(folders: Option<Folders>, wake: Wake) -> Self {
        let (moves, moved) = mpsc::channel();
        Self { transfers: Transfers::new(folders), moves, moved, wake }
    }

    pub(crate) fn transfers(&self) -> &Transfers {
        &self.transfers
    }

    pub(crate) fn step(&mut self, event: Event) -> Effect {
        self.transfers.step(event)
    }

    /// Moves the file written at `from` to `to` on a thread of its own; it answers as
    /// [`Event::Moved`] for `id`, among [`Self::moved`].
    pub(crate) fn start_move(&self, id: TransferId, from: PathBuf, to: PathBuf) {
        let (moves, wake) = (self.moves.clone(), self.wake.clone());
        let started = rune::task::spawn("ore-save-file", move || {
            let moved = write::move_whole(&from, &to).map_err(|err| err.to_string());
            // Sending fails only once the window has gone, and with it anyone to wake.
            if moves.send(Event::Moved(id, moved)).is_ok() {
                wake.wake();
            }
        });
        if let Err(err) = started {
            let why = format!("Ore couldn’t start the thread that saves it: {err}");
            // The receiving end is this one's own, so it is there to take it.
            self.moves.send(Event::Moved(id, Err(why))).ok();
        }
    }

    /// Writes `data` to `to` on a thread of its own, whole or not at all; it answers as
    /// [`Event::Moved`] for `id`, among [`Self::moved`].
    pub(crate) fn start_put(&self, id: TransferId, data: Arc<[u8]>, to: PathBuf) {
        let (moves, wake) = (self.moves.clone(), self.wake.clone());
        let started = rune::task::spawn("ore-save-message", move || {
            let put = write::write_whole(&to, |out| out.write_all(&data).map(|()| true));
            let put = put.map(|_| ()).map_err(|err| err.to_string());
            if moves.send(Event::Moved(id, put)).is_ok() {
                wake.wake();
            }
        });
        if let Err(err) = started {
            let why = format!("Ore couldn’t start the thread that saves it: {err}");
            self.moves.send(Event::Moved(id, Err(why))).ok();
        }
    }

    /// The moves finished since the last look.
    pub(crate) fn moved(&self) -> impl Iterator<Item = Event> + '_ {
        self.moved.try_iter()
    }
}

#[cfg(test)]
mod tests;

/// The files of mail, opened and saved from the window.
impl App {
    /// Takes in the saved files moved where the person chose, or that couldn't be.
    pub(super) fn take_moved(&mut self, tx: &mut Tx) {
        let moved: Vec<Event> = self.files.moved().collect();
        for event in moved {
            self.step_files(event, tx);
        }
    }

    /// Opens file `part` of `message` in the app the system opens its kind with. The reader has
    /// asked the person first where opening it could harm them.
    pub(crate) fn open_file(&mut self, message: MessageId, part: &str, tx: &mut Tx) {
        let Some(name) = self.file_name(message, part) else { return };
        self.step_files(Event::Open { file: FileRef::new(message, part), name }, tx);
    }

    /// Opens `file`, attached to a message being written, from what the message holds. The composer has asked
    /// the person first where opening it could harm them.
    pub(crate) fn open_attached(&mut self, file: OutgoingAttachment, tx: &mut Tx) {
        self.step_files(Event::Show { name: file.name, data: file.data }, tx);
    }

    /// Asks where to save file `part` of `message`, in the system's Save dialog, which starts in
    /// the person's downloads and asks before replacing a file, and saves it there.
    pub(crate) fn save_file(&mut self, message: MessageId, part: &str, tx: &mut Tx) {
        let Some(name) = self.file_name(message, part) else { return };
        let file = FileRef::new(message, part);
        let options = FileDialogOptions {
            title: "Save Attachment".to_owned(),
            directory: self.files.transfers().downloads(),
            file_name: Some(name.clone()),
            ..FileDialogOptions::default()
        };
        tx.save_file(options, move |app: &mut App, chosen, tx| match chosen {
            Ok(Some(to)) => app.step_files(Event::Save { file, name, to }, tx),
            // The person changed their mind.
            Ok(None) => {}
            Err(err) => app.tell(format!("Couldn’t save “{name}”: {err}.")),
        });
    }

    /// Prints `messages`, a conversation oldest first: the page that prints it opens in the
    /// person's browser, which prints it. Pictures on the web print where the person loads them
    /// for every message.
    pub(crate) fn print(&mut self, messages: Vec<MessageId>, tx: &mut Tx) {
        let store = &self.store;
        let found: Vec<&Message> = messages.iter().filter_map(|&id| store.message(id)).collect();
        let Some(last) = found.last() else { return };
        let people = |addresses: &[Address]| addresses.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ");
        let printed = found
            .iter()
            .map(|message| Printed {
                from: message.from.to_string(),
                date: format::long_date(message.received),
                to: people(&message.to),
                cc: people(&message.cc),
                preview: message.preview.clone(),
                remote_images: reader::loads_remote_images(self, message.id),
            })
            .collect();
        let account = store
            .account(last.account)
            .map(|account| Address { name: account.display_name.clone(), email: account.email.clone() }.to_string());
        let printout = Printout {
            subject: last.display_subject().to_owned(),
            account: account.unwrap_or_default(),
            messages: printed,
        };
        let messages = found.iter().map(|message| message.id).collect();
        self.step_files(Event::Print { printout: Box::new(printout), messages }, tx);
    }

    /// What is under way with file `part` of `message`.
    pub(crate) fn file_state(&self, message: MessageId, part: &str) -> FileState {
        self.files.transfers().state(message, part)
    }

    /// The name file `part` of `message` is written under. `None`, said, when it has no such file.
    fn file_name(&mut self, message: MessageId, part: &str) -> Option<String> {
        match self.store.attachment(message, part) {
            Ok(attachment) => Some(attachment.file_name(Platform::current())),
            Err(err) => {
                self.report(err);
                None
            }
        }
    }

    /// Moves the transfers of files on by `event`, and does what that asks.
    pub(super) fn step_files(&mut self, event: Event, tx: &mut Tx) {
        match self.files.step(event) {
            Effect::None => {}
            Effect::Write { id, file, to } => {
                // Saved first, so the disk, doing its jobs in order, finds a file that just came.
                self.save_changes();
                if !self.disk.write_file(id, file, to) {
                    let why = "Ore’s thread that keeps your mail stopped".to_owned();
                    self.step_files(Event::Written(id, Err(why)), tx);
                }
            }
            Effect::Print { id, printout, messages, to } => {
                // Saved first, so the disk finds every body that just came.
                self.save_changes();
                if !self.disk.print(id, printout, messages, to) {
                    let why = "Ore’s thread that keeps your mail stopped".to_owned();
                    self.step_files(Event::Written(id, Err(why)), tx);
                }
            }
            Effect::Open { path, name } => {
                if let Err(err) = tx.open_path(&path) {
                    let why = match err {
                        OpenPathError::Failed(why) => why,
                        other => other.to_string(),
                    };
                    self.tell(format!("Couldn’t open “{name}”: {why}."));
                }
            }
            Effect::Move { id, from, to } => self.files.start_move(id, from, to),
            Effect::Put { id, data, to } => self.files.start_put(id, data, to),
            Effect::Tell(problem) => self.tell(problem),
        }
    }
}
