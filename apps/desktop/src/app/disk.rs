//! The mail on disk, kept by a thread of its own so no read or write holds up a frame.
//!
//! The window works from the [`MailStore`] in memory. After each frame what changed in it goes
//! to the disk thread to be written ([`Disk::save`]), and a body the reader opens is read from
//! there ([`Disk::body`]). The thread does its jobs one at a time, in the order they were sent,
//! so a body asked for after it was saved is always found.
//!
//! Search asks the disk for the bodies that hold its words ([`Disk::find`]), and for excerpts of
//! where they hold them ([`Disk::excerpts`]). A find the window asked for again before its turn
//! came is skipped: the window waits only on the last.
//!
//! A file the person opens or saves is written out from where its bytes are kept
//! ([`Disk::write_file`]); what an earlier run wrote out goes as the disk starts
//! ([`Disk::empty`]), before anything is written.
//!
//! A file that couldn't be opened is left as it was. The person can have it opened again
//! ([`Disk::open`]), or set aside, its files moved into a backup, and a new one opened in its
//! place ([`Disk::start_over`]).
//!
//! A save that fails (a disk full or failing) is kept, and tried again with the next save, the
//! later records standing over its own; until then, a body it holds is read from it. Closing
//! ([`Disk::close`]) saves the last changes and waits for the file to close, the one time the
//! window waits on the disk: the app is going, and what isn't written then is lost.

use std::io::{self, Write as _};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use ore_core::search::{BodyHits, excerpt};
use ore_core::{Body, Changes, MailStore, MessageId};
use ore_feature_message_list::{BodySearch, ExcerptRequest};
use ore_store::Database;

use super::files::{self, FileRef, TransferId};
use super::mail::Unopened;
use super::wake::Wake;

/// The longest closing waits for the last changes to be written.
const CLOSE_WAIT: Duration = Duration::from_secs(5);

/// Where the mail is kept.
pub(crate) enum Source {
    /// The person's mail, in the file at this path.
    File(PathBuf),
    /// Mail kept in memory for this run alone: the demo, a snapshot, a test.
    Memory,
}

/// What the disk finished, for the window to take in.
pub(crate) enum Done {
    /// The file's mail, its conversations and lists worked out: the store to put in place of
    /// the empty one the window opened with.
    Loaded(Box<MailStore>),
    /// The mail file couldn't be opened, and is as it was.
    Unopened(Unopened),
    /// Mail can't be kept at all: why, as a sentence.
    Failed(String),
    /// A save failed, why; it's tried again with the next one. Said once, when saving starts to
    /// fail, not again for every save that fails after it.
    SaveFailed(String),
    /// A message's body: `None` where none was saved.
    Body(MessageId, Result<Option<Body>, String>),
    /// The bodies holding what a search looks for.
    Found(BodySearch, Result<BodyHits, String>),
    /// The excerpts a request asked for, one for each of its messages: `None` where the body
    /// doesn't hold the words.
    Excerpts(ExcerptRequest, Result<Vec<Option<String>>, String>),
    /// A file written out for a transfer: false when its bytes aren't on this computer.
    Written(TransferId, Result<bool, String>),
    /// Everything sent before closing is done, and the file is closed.
    Closed,
}

/// The window's side of the disk thread.
pub(crate) struct Disk {
    /// Where jobs go, until the disk is closed or its thread is found stopped.
    jobs: Option<Sender<Job>>,
    /// The thread's answers come in here; the disk also answers itself through `answers` when
    /// the thread can't.
    answers: Sender<Done>,
    finished: Receiver<Done>,
    /// How many finds have been asked for, shared with the thread: a find that is no longer the
    /// last by its turn is skipped.
    finds: Arc<AtomicU64>,
}

enum Job {
    Open(Source),
    /// Set the file at `path` aside, into a backup named for `stamp`, and open a new one.
    StartOver {
        path: PathBuf,
        stamp: String,
    },
    Save(Changes),
    Body(MessageId),
    /// The find asked for `nth`.
    Find {
        nth: u64,
        search: BodySearch,
    },
    Excerpts(ExcerptRequest),
    /// Write `file` out to `to`, for transfer `id`.
    WriteFile {
        id: TransferId,
        file: FileRef,
        to: PathBuf,
    },
    /// Remove these folders of files written out, and what they hold.
    Empty(Vec<PathBuf>),
    Close,
}

impl Disk {
    /// Starts the disk thread, opening the mail at `source`. Its answers wake the window
    /// through `wake`.
    pub(crate) fn start(source: Source, wake: Wake) -> Self {
        let (jobs, inbox) = mpsc::channel();
        let (answers, finished) = mpsc::channel();
        let finds = Arc::new(AtomicU64::new(0));
        let mut keeper = Keeper {
            database: None,
            unsaved: Changes::default(),
            answers: answers.clone(),
            wake,
            finds: finds.clone(),
        };
        let mut disk = Self { jobs: Some(jobs), answers, finished, finds };
        match rune::task::serve("ore-disk", inbox, move |job| keeper.run(job)) {
            // Should the thread stop before it opens the mail, sending says so.
            Ok(()) => {
                disk.send(Job::Open(source));
            }
            Err(err) => disk.stopped(format!("Ore couldn’t start the thread that keeps your mail: {err}.")),
        }
        disk
    }

    /// Opens the mail at `source` again, after it couldn't be opened.
    pub(crate) fn open(&mut self, source: Source) {
        self.send(Job::Open(source));
    }

    /// Moves the mail file at `path` aside, into a backup folder beside it named for `stamp`,
    /// and opens a new one in its place.
    pub(crate) fn start_over(&mut self, path: PathBuf, stamp: String) {
        self.send(Job::StartOver { path, stamp });
    }

    /// Writes `changes`, after everything sent before them.
    pub(crate) fn save(&mut self, changes: Changes) {
        self.send(Job::Save(changes));
    }

    /// Reads `message`'s body; it comes as [`Done::Body`].
    pub(crate) fn body(&mut self, message: MessageId) {
        self.send(Job::Body(message));
    }

    /// Finds the bodies holding what `search` looks for, in what was saved before it; they come
    /// as [`Done::Found`], unless another find is asked for before this one's turn.
    pub(crate) fn find(&mut self, search: BodySearch) {
        let nth = self.finds.fetch_add(1, Ordering::Relaxed) + 1;
        self.send(Job::Find { nth, search });
    }

    /// Cuts the excerpts `request` asks for, from what was saved before it; they come as
    /// [`Done::Excerpts`].
    pub(crate) fn excerpts(&mut self, request: ExcerptRequest) {
        self.send(Job::Excerpts(request));
    }

    /// Writes `file` out to `to`, whole, from what was saved before it; it is done as
    /// [`Done::Written`] for `id`. False when the disk can't take it: it is closed, or its
    /// thread stopped.
    pub(crate) fn write_file(&mut self, id: TransferId, file: FileRef, to: PathBuf) -> bool {
        self.send(Job::WriteFile { id, file, to })
    }

    /// Removes `folders`, of files an earlier run wrote out, before the disk writes any more.
    pub(crate) fn empty(&mut self, folders: Vec<PathBuf>) {
        self.send(Job::Empty(folders));
    }

    /// What the disk finished since the last look.
    pub(crate) fn finished(&self) -> impl Iterator<Item = Done> + '_ {
        self.finished.try_iter()
    }

    /// Writes `last`, the store's final changes, and closes the file, waiting up to
    /// [`CLOSE_WAIT`] for that: a disk that hangs mustn't keep the app from quitting. Nothing is
    /// sent after; closing again does nothing.
    pub(crate) fn close(&mut self, last: Changes) {
        if !last.is_empty() {
            self.send(Job::Save(last));
        }
        if !self.send(Job::Close) {
            return;
        }
        self.jobs = None;
        let deadline = rune::time::now() + CLOSE_WAIT;
        while let Some(left) = deadline.checked_duration_since(rune::time::now()) {
            match self.finished.recv_timeout(left) {
                Ok(Done::Closed) | Err(_) => return,
                // Answers no one is waiting for now.
                Ok(_) => {}
            }
        }
    }

    /// Hands `job` to the thread. False when it can't be: the disk is closed, or its thread
    /// stopped, which the window then hears as [`Done::Failed`].
    fn send(&mut self, job: Job) -> bool {
        let Some(jobs) = &self.jobs else { return false };
        if jobs.send(job).is_ok() {
            return true;
        }
        self.stopped("Ore's thread that keeps your mail stopped unexpectedly.".to_owned());
        false
    }

    /// The thread is gone: nothing more can be sent, and the window hears `why`.
    fn stopped(&mut self, why: String) {
        self.jobs = None;
        // The receiving end is this disk's own, so it is there to take it.
        self.answers.send(Done::Failed(why)).ok();
    }
}

/// The disk thread's side: the database once open, and the changes a failed save left.
struct Keeper {
    database: Option<Database>,
    unsaved: Changes,
    answers: Sender<Done>,
    wake: Wake,
    /// How many finds the window has asked for.
    finds: Arc<AtomicU64>,
}

impl Keeper {
    fn run(&mut self, job: Job) -> ControlFlow<()> {
        match job {
            Job::Open(source) => self.open(source),
            Job::StartOver { path, stamp } => self.start_over(path, &stamp),
            Job::Save(changes) => self.save(changes),
            Job::Body(message) => {
                let body = self.body(message);
                self.answer(Done::Body(message, body));
            }
            // A later find stands in for this one.
            Job::Find { nth, search } if nth == self.finds.load(Ordering::Relaxed) => {
                let hits = self.find(&search);
                self.answer(Done::Found(search, hits));
            }
            Job::Find { .. } => {}
            Job::Excerpts(request) => {
                let cut = self.excerpts(&request);
                self.answer(Done::Excerpts(request, cut));
            }
            Job::WriteFile { id, file, to } => {
                let written = self.write_file(&file, &to).map_err(|err| err.to_string());
                self.answer(Done::Written(id, written));
            }
            Job::Empty(folders) => files::empty(&folders),
            Job::Close => {
                // Closing the connection folds its write-ahead log back into the file.
                self.database = None;
                self.answer(Done::Closed);
                return ControlFlow::Break(());
            }
        }
        ControlFlow::Continue(())
    }

    fn open(&mut self, source: Source) {
        match source {
            Source::Memory => match Database::in_memory() {
                Ok(database) => self.database = Some(database),
                Err(err) => self.answer(Done::Failed(format!("Ore couldn’t keep mail in memory: {err}."))),
            },
            Source::File(path) => match load(&path) {
                Ok((database, store)) => {
                    self.database = Some(database);
                    self.answer(Done::Loaded(Box::new(store)));
                }
                Err(why) => self.answer(Done::Unopened(Unopened { path, why })),
            },
        }
    }

    /// Sets the file at `path` aside and opens a new one in its place. When it can't be set
    /// aside, it is as it was, and the window hears why.
    fn start_over(&mut self, path: PathBuf, stamp: &str) {
        // A file can't be open while it moves.
        self.database = None;
        match Database::set_aside(&path, stamp) {
            Ok(_) => self.open(Source::File(path)),
            Err(err) => {
                let why = format!("Ore couldn’t set your mail file aside to start over. {err}.");
                self.answer(Done::Unopened(Unopened { path, why }));
            }
        }
    }

    /// Writes `changes` with any a failed save left, all in one. Without a database (it couldn't
    /// be opened, which the window was told) there is nowhere to write them.
    fn save(&mut self, changes: Changes) {
        let Some(database) = &mut self.database else { return };
        let failing = !self.unsaved.is_empty();
        self.unsaved.merge(changes);
        match database.save(&self.unsaved) {
            Ok(()) => self.unsaved = Changes::default(),
            Err(err) if !failing => self.answer(Done::SaveFailed(err.to_string())),
            Err(_) => {}
        }
    }

    /// `message`'s body: from a save still to be written, else from the file.
    fn body(&self, message: MessageId) -> Result<Option<Body>, String> {
        if let Some(body) = self.unsaved.body(message) {
            return Ok(Some(body.clone()));
        }
        let Some(database) = &self.database else { return Ok(None) };
        database.body(message).map_err(|err| err.to_string())
    }

    /// Writes `file` out to `to`: from a save still to be written, else from the file. False
    /// when neither holds it.
    fn write_file(&self, file: &FileRef, to: &Path) -> io::Result<bool> {
        if let Some(data) = self.unsaved.file(file.message, &file.part) {
            return files::write_whole(to, |out| out.write_all(data).map(|()| true));
        }
        let Some(database) = &self.database else { return Ok(false) };
        files::write_whole(to, |out| database.write_file(file.message, &file.part, out).map_err(io::Error::other))
    }

    /// The bodies holding what `search` looks for. Without a database there are none.
    fn find(&self, search: &BodySearch) -> Result<BodyHits, String> {
        let Some(database) = &self.database else { return Ok(BodyHits::default()) };
        database.search_bodies(search.needles()).map_err(|err| err.to_string())
    }

    /// The excerpts `request` asks for, cut from what search reads of each message.
    fn excerpts(&self, request: &ExcerptRequest) -> Result<Vec<Option<String>>, String> {
        let Some(database) = &self.database else { return Ok(vec![None; request.messages().len()]) };
        request
            .messages()
            .iter()
            .map(|&message| {
                let text = database.search_text(message).map_err(|err| err.to_string())?;
                Ok(text.and_then(|text| excerpt(request.words(), &text)))
            })
            .collect()
    }

    fn answer(&self, done: Done) {
        // Sending fails only once the window has gone, and with it anyone to wake.
        if self.answers.send(done).is_ok() {
            self.wake.wake();
        }
    }
}

/// Opens the file at `path` and restores the store it holds.
fn load(path: &Path) -> Result<(Database, MailStore), String> {
    // Opening changes nothing that isn't Ore's own (a newer Ore's file, another program's), and
    // saying so spares the person a worry.
    let couldnt = |why: &dyn std::fmt::Display| {
        format!("Ore couldn’t open {}: {why}. Ore left the file as it was.", path.display())
    };
    let database = Database::open(path).map_err(|err| couldnt(&err))?;
    let saved = database.load().map_err(|err| couldnt(&err))?;
    let store = MailStore::restore(saved).map_err(|err| couldnt(&format!("it holds mail that can’t be: {err}")))?;
    Ok((database, store))
}

#[cfg(test)]
mod tests;
