//! The files attached to mail, opened, saved and printed. Their bytes are in the mail file, or in a
//! save still on its way there, where only the disk thread reads them: opening or saving a file
//! starts with the disk writing it out. One whose message was never downloaded comes from its
//! server first.
//!
//! Opening writes a copy into Ore's folder of opened files, a folder for each file
//! (`<message>-<part>/<name>`), and has the system open it. A file attached to a message being
//! written opens so too, from what the message holds. The copy can't be written to: it is for
//! looking at, and an app the person changes it in asks them where to keep that. Copies go some
//! days after they were last opened ([`Folders::tidy`]). A file that took a download opens only
//! where the person still reads its message, and is offered to them otherwise: a window that comes
//! up long after they went on to something else takes what they are typing.
//!
//! Saving asks where first, so the dialog comes up at once. The disk writes the file out into
//! Ore's folder of files being saved, and a thread of the save's own puts it where the person
//! chose: a copy onto another disk or a network share takes seconds, or hangs while a share
//! doesn't answer, and mustn't hold up the thread that keeps the mail. Saving every file of a
//! message is a save for each, told of once when some couldn't be.
//!
//! Every file written carries the system's mark for files that came from elsewhere
//! ([`quarantine`]), so the system checks what opening it does.
//!
//! Printing a conversation is an open too ([`printing`]): the disk writes the page that prints it
//! into a folder of its own among the opened files, and the system opens it in the person's
//! browser, which prints it.
//!
//! Each is a transfer, moved on by [`Transfers::step`]; [`Files`] puts saved files in their places,
//! and the window starts them with `App::open_file`, `App::save_file`, `App::save_files` and
//! `App::print`.

mod folders;
mod printing;
mod quarantine;
mod transfers;
mod write;

use std::io::{self, Write as _};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Instant;

use ore_core::{Attachment, MessageId, OutgoingAttachment, Platform};
use ore_feature_reader::{self as reader, FileState};
use rune::{FileDialogOptions, OpenPathError, Tx};

pub(crate) use folders::Folders;
pub(crate) use transfers::{Event, TransferId, Transfers, Written};
pub(crate) use write::{Destination, Out, why};

use super::sync::Asked;
use super::wake::Wake;
use super::{App, Notice};
use transfers::Effect;

/// One of a message's files.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct FileRef {
    pub(crate) message: MessageId,
    pub(crate) part: String,
}

impl FileRef {
    pub(crate) fn new(message: MessageId, part: &str) -> Self {
        Self { message, part: part.to_owned() }
    }
}

/// The transfers, and the threads that write out what the window holds and put saved files where the
/// person chose.
pub(crate) struct Files {
    transfers: Transfers,
    /// Where the threads say what came of it, and the window hears so.
    answers: Sender<Event>,
    answered: Receiver<Event>,
    wake: Wake,
}

impl Files {
    pub(crate) fn new(folders: Option<Folders>, wake: Wake) -> Self {
        let (answers, answered) = mpsc::channel();
        Self { transfers: Transfers::new(folders), answers, answered, wake }
    }

    pub(crate) fn transfers(&self) -> &Transfers {
        &self.transfers
    }

    /// Calls each message something is under way with as `now` calls it.
    pub(super) fn rename(&mut self, now: impl Fn(MessageId) -> MessageId) {
        self.transfers.rename(now);
    }

    fn step(&mut self, event: Event) -> Vec<Effect> {
        self.transfers.step(event)
    }

    /// Writes `data` out to `out`, answering for `id` as the disk does.
    fn start_put(&self, id: TransferId, data: Arc<[u8]>, out: Out) {
        let write = move || match out.write(|file| file.write_all(&data).map(|()| true))? {
            Some(path) => Ok(Written::At(path)),
            None => Err(io::ErrorKind::NotFound.into()),
        };
        self.start(write, move |written| Event::Written(id, written));
    }

    /// Puts the file written at `from` at `to`, answering for `id`.
    fn start_place(&self, id: TransferId, from: PathBuf, to: Destination) {
        self.start(move || write::place(&from, &to), move |placed| Event::Placed(id, placed));
    }

    /// Runs `work` on a thread of its own, what comes of it among [`Self::answered`] as `answer`
    /// says it.
    fn start<T>(
        &self,
        work: impl FnOnce() -> io::Result<T> + Send + 'static,
        answer: impl Fn(Result<T, String>) -> Event + Copy + Send + 'static,
    ) {
        let (answers, wake) = (self.answers.clone(), self.wake.clone());
        let started = rune::task::spawn("ore-file", move || {
            let came = work().map_err(|err| why(&err));
            // Sending fails only once the window has gone, and with it anyone to wake.
            if answers.send(answer(came)).is_ok() {
                wake.wake();
            }
        });
        if let Err(err) = started {
            let why = format!("Ore couldn’t start the thread that writes it: {err}");
            // The receiving end is this one's own, so it is there to take it.
            self.answers.send(answer(Err(why))).ok();
            self.wake.wake();
        }
    }

    /// What the threads finished since the last look.
    fn answered(&self) -> impl Iterator<Item = Event> + '_ {
        self.answered.try_iter()
    }

    /// The next thing a thread finishes, waited for until `deadline`.
    fn answered_by(&self, deadline: Instant) -> Option<Event> {
        let left = deadline.checked_duration_since(rune::time::now())?;
        self.answered.recv_timeout(left).ok()
    }
}

/// `said`, a sentence without its full stop, and `why`: a server's own sentence after it, anything
/// else as its end.
pub(super) fn because(said: &str, why: &str) -> String {
    if why.ends_with('.') { format!("{said}. {why}") } else { format!("{said}: {why}.") }
}

/// `names` as a sentence lists files: each in quotes, the first two of many.
pub(crate) fn listed(names: &[String]) -> String {
    let quoted = |names: &[String]| names.iter().map(|name| format!("“{name}”")).collect::<Vec<_>>().join(", ");
    match names {
        [] => String::new(),
        [only] => quoted(std::slice::from_ref(only)),
        [first @ .., last] if first.len() < 3 => format!("{} and “{last}”", quoted(first)),
        [first, second, rest @ ..] => format!("“{first}”, “{second}” and {} others", rest.len()),
    }
}

#[cfg(test)]
mod tests;

/// The files of mail, opened and saved from the window.
impl App {
    /// Takes in what the threads of files finished: files written out, and saved ones that are where
    /// the person chose, or couldn't be put there.
    pub(super) fn take_files(&mut self, tx: &mut Tx) {
        let answered: Vec<Event> = self.files.answered().collect();
        for event in answered {
            self.step_files(event, tx);
        }
    }

    /// Opens file `part` of `message` in the app the system opens its kind with. The reader has
    /// asked the person first where opening it could harm them.
    pub(crate) fn open_file(&mut self, message: MessageId, part: &str, tx: &mut Tx) {
        let Some(name) = self.file_name(message, part) else { return };
        self.step_files(Event::Open { file: FileRef::new(message, part), name }, tx);
    }

    /// Opens `file`, attached to a message being written, from what the message holds. The composer
    /// has asked the person first where opening it could harm them.
    pub(crate) fn open_attached(&mut self, file: OutgoingAttachment, tx: &mut Tx) {
        self.step_files(Event::OpenHeld { name: file.file_name(Platform::current()), data: file.data }, tx);
    }

    /// Asks where to save file `part` of `message`, and saves it there.
    pub(crate) fn save_file(&mut self, message: MessageId, part: &str, tx: &mut Tx) {
        let Some(name) = self.file_name(message, part) else { return };
        let file = FileRef::new(message, part);
        self.ask_where("Save Attachment", name, tx, |app, name, to, tx| {
            app.step_files(Event::Save { file, name, to }, tx);
        });
    }

    /// Asks for a folder, which starts as the person's downloads, and saves every file of `message`
    /// there: under its own name, or one beside it where that is taken.
    pub(crate) fn save_files(&mut self, message: MessageId, tx: &mut Tx) {
        let Some(found) = self.store.message(message) else { return };
        let files: Vec<(FileRef, String)> = found
            .files()
            .map(|file| (FileRef::new(message, &file.part), file.file_name(Platform::current())))
            .collect();
        if files.is_empty() {
            return;
        }
        let options = FileDialogOptions {
            title: "Save Attachments".to_owned(),
            directory: self.files.transfers().downloads(),
            confirm_label: Some("Save".to_owned()),
            ..FileDialogOptions::default()
        };
        tx.open_folder(options, move |app: &mut App, chosen, tx| match chosen {
            Ok(Some(folder)) => app.step_files(Event::SaveAll { files, folder }, tx),
            // The person changed their mind.
            Ok(None) => {}
            Err(err) => app.tell(because("Couldn’t ask where to save the attachments", &err.to_string())),
        });
    }

    /// Asks where to save the file named `name`, in the system's Save dialog under `title`, and goes
    /// on with `then` where the person chose. The dialog starts in their downloads, asks before
    /// replacing a file, and offers the file's own kind first, for it to keep the extension that
    /// opens it.
    pub(super) fn ask_where(
        &mut self,
        title: &str,
        name: String,
        tx: &mut Tx,
        then: impl FnOnce(&mut App, String, Destination, &mut Tx) + 'static,
    ) {
        let extension = std::path::Path::new(&name).extension().and_then(|own| own.to_str()).map(str::to_owned);
        let kinds = extension
            .iter()
            .flat_map(|own| [(own.to_uppercase(), vec![own.clone()]), ("All Files".to_owned(), vec!["*".to_owned()])]);
        let options = FileDialogOptions {
            title: title.to_owned(),
            directory: self.files.transfers().downloads(),
            file_name: Some(name.clone()),
            filters: kinds.collect(),
            ..FileDialogOptions::default()
        };
        tx.save_file_with_filter(options, move |app: &mut App, chosen, tx| match chosen {
            Ok(Some(chosen)) => {
                let left_off = chosen.filter_index == Some(0) && chosen.path.extension().is_none();
                let extension = extension.filter(|_| left_off);
                then(app, name, Destination::Chosen { path: chosen.path, extension }, tx);
            }
            // The person changed their mind.
            Ok(None) => {}
            Err(err) => app.tell(because(&format!("Couldn’t save “{name}”"), &err.to_string())),
        });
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

    /// `message` was downloaded, or couldn't be, for the transfers that wait for it.
    pub(super) fn fetched_for_files(&mut self, message: MessageId, came: Result<(), String>, tx: &mut Tx) {
        self.step_files(Event::Fetched { message, came }, tx);
    }

    /// Ore is closing: gives the files being saved until `deadline` to be where the person chose. One
    /// still to come from its server isn't waited for: there is no window left to hear of it.
    pub(super) fn finish_saving_by(&mut self, deadline: Instant, tx: &mut Tx) {
        while self.files.transfers().saves_wait_for_disk()
            && let Some(done) = self.disk.finished_by(deadline)
        {
            self.take_done(done, tx);
        }
        while self.files.transfers().saves_wait_for_threads()
            && let Some(answer) = self.files.answered_by(deadline)
        {
            self.step_files(answer, tx);
        }
    }

    /// Moves the transfers of files on by `event`, and does what that asks.
    pub(super) fn step_files(&mut self, event: Event, tx: &mut Tx) {
        for effect in self.files.step(event) {
            self.run_files(effect, tx);
        }
    }

    fn run_files(&mut self, effect: Effect, tx: &mut Tx) {
        match effect {
            Effect::Write { id, file, out } => {
                // A picture the page shows is kept with the page, by its Content-ID.
                let content_id = self.store.attachment(file.message, &file.part).ok();
                let content_id = content_id.and_then(|part: &Attachment| part.content_id.clone());
                // Saved first, so the disk, doing its jobs in order, finds a file that just came.
                self.save_changes();
                let taken = self.disk.write_file(id, file, content_id, out);
                self.written_or_stopped(id, taken, tx);
            }
            Effect::WritePage { id, messages, failed, out } => {
                let (messages, printout) = self.printout(messages, &failed);
                self.save_changes();
                let taken = self.disk.print(id, printout, messages, out);
                self.written_or_stopped(id, taken, tx);
            }
            Effect::Fetch(message) => {
                let why = match self.download_whole(message) {
                    Asked::Downloading => return,
                    Asked::Failed(why) => why.to_string(),
                    Asked::Nowhere => "it isn’t on this computer".to_owned(),
                };
                self.fetched_for_files(message, Err(why), tx);
            }
            Effect::Open { path, name } => self.open_written(&path, &name, tx),
            Effect::OpenLate { path, name, messages } => {
                let shown = reader::shown(self);
                if messages.iter().any(|message| shown.contains(message)) {
                    self.open_written(&path, &name, tx);
                } else {
                    self.notices.say(Notice::ready(name, path));
                }
            }
            Effect::Place { id, from, to } => self.files.start_place(id, from, to),
            Effect::Put { id, data, out } => self.files.start_put(id, data, out),
            Effect::Tell(problem) => self.tell(problem),
        }
    }

    /// Ends transfer `id` when the disk hasn't `taken` its file to write.
    fn written_or_stopped(&mut self, id: TransferId, taken: bool, tx: &mut Tx) {
        if !taken {
            let why = "Ore’s thread that keeps your mail stopped".to_owned();
            self.step_files(Event::Written(id, Err(why)), tx);
        }
    }

    /// Opens the file notice `id` says is ready, and closes the notice.
    pub(crate) fn open_ready(&mut self, id: u64, tx: &mut Tx) {
        let found = self.notices.showing().find(|(showing, _)| *showing == id);
        let Some((_, Notice::Ready { name, path, .. })) = found else { return };
        let (name, path) = (name.clone(), path.clone());
        self.dismiss_notice(id, tx.clock());
        self.open_written(&path, &name, tx);
    }

    /// Has the system open the file Ore wrote at `path`, named `name`.
    fn open_written(&mut self, path: &std::path::Path, name: &str, tx: &mut Tx) {
        if let Err(err) = tx.open_path(path) {
            let why = match err {
                OpenPathError::Failed(why) => why,
                other => other.to_string(),
            };
            self.tell(because(&format!("Couldn’t open “{name}”"), &why));
        }
    }
}
