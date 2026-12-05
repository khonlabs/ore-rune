//! The mail on disk, kept by a thread of its own so no read or write holds up a frame.
//!
//! The window works from the [`MailStore`] in memory. After each frame what changed in it goes
//! to the disk thread to be written ([`Disk::save`]), and a body the reader opens is read from
//! there ([`Disk::body`]). The thread does its jobs one at a time, in the order they were sent,
//! so a body asked for after it was saved is always found.
//!
//! A file that couldn't be opened is left as it was. The person can have it opened again
//! ([`Disk::open`]), or set aside, its files moved into a backup, and a new one opened in its
//! place ([`Disk::start_over`]).
//!
//! A save that fails (a disk full or failing) is kept, and tried again with the next save, the
//! later records standing over its own; until then, a body it holds is read from it. Closing
//! ([`Disk::close`]) saves the last changes and waits for the file to close, the one time the
//! window waits on the disk: the app is going, and what isn't written then is lost.

use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use ore_core::{Body, Changes, MailStore, MessageId};
use ore_store::Database;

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
    Close,
}

impl Disk {
    /// Starts the disk thread, opening the mail at `source`. Its answers wake the window
    /// through `wake`.
    pub(crate) fn start(source: Source, wake: Wake) -> Self {
        let (jobs, inbox) = mpsc::channel();
        let (answers, finished) = mpsc::channel();
        let mut keeper = Keeper { database: None, unsaved: Changes::default(), answers: answers.clone(), wake };
        let mut disk = Self { jobs: Some(jobs), answers, finished };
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
