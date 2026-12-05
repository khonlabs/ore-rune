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
//! Each open and save is a transfer, moved on by [`Transfers::step`]; [`Files`] runs the moves.

mod quarantine;
mod write;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};

use ore_core::{MessageId, Platform, filename};
use rune::dirs::AppDirs;

pub(crate) use write::{empty, write_whole};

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
    file: FileRef,
    /// The file's name on disk, which messages about it give.
    name: String,
    step: Step,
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
    /// Have the system open the copy at `path` of the file named `name`.
    Open {
        path: PathBuf,
        name: String,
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
            Event::Save { file, name, to } => self.save(file, name, to),
            Event::Written(id, written) => self.written(id, written),
            Event::Moved(id, moved) => match (self.live.remove(&id), moved) {
                (Some(transfer), Err(why)) => Effect::Tell(couldnt(transfer.step.doing(), &transfer.name, &why)),
                (Some(_), Ok(())) | (None, _) => Effect::None,
            },
        }
    }

    /// Whether `message`'s file `part` is being saved, which its Save button shows.
    pub(crate) fn is_saving(&self, message: MessageId, part: &str) -> bool {
        self.live
            .values()
            .any(|transfer| transfer.file.message == message && transfer.file.part == part && transfer.step.saves())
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
        let opening = |transfer: &Transfer| transfer.file == file && matches!(transfer.step, Step::Opening { .. });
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
        self.live.insert(id, Transfer { file: file.clone(), name, step });
        Effect::Write { id, file, to }
    }

    fn written(&mut self, id: TransferId, written: Result<bool, String>) -> Effect {
        let Some(Transfer { file, name, step }) = self.live.remove(&id) else { return Effect::None };
        let doing = step.doing();
        match (step, written) {
            (Step::Opening { copy }, Ok(true)) => Effect::Open { path: copy, name },
            (Step::Writing { written, to }, Ok(true)) => {
                self.live.insert(id, Transfer { file, name, step: Step::Moving });
                Effect::Move { id, from: written, to }
            }
            // The disk doesn't write a file twice.
            (Step::Moving, _) => {
                self.live.insert(id, Transfer { file, name, step: Step::Moving });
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

    /// The moves finished since the last look.
    pub(crate) fn moved(&self) -> impl Iterator<Item = Event> + '_ {
        self.moved.try_iter()
    }
}

#[cfg(test)]
mod tests;
