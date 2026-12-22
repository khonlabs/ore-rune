//! The mail and the calendars on disk, kept by a thread of its own so no read or write holds up a
//! frame.
//!
//! The window works from the [`MailStore`] and the [`CalendarStore`] in memory. After each frame
//! what changed in them goes to the disk thread to be written ([`Disk::save`]), and a body the
//! reader opens is read from there ([`Disk::body`]). The thread does its jobs one at a time, in the
//! order they were sent, so a body asked for after it was saved is always found.
//!
//! The calendars are kept in the mail's file, apart from the mail: calendars that can't be read
//! are let go as the file opens, to be read again from their services, and the mail opens as
//! ever ([`Loaded::calendars_unread`]).
//!
//! Search asks the disk for the bodies that hold its words ([`Disk::find`]), and for excerpts of
//! where they hold them ([`Disk::excerpts`]). A find the window asked for again before its turn
//! came is skipped: the window waits only on the last.
//!
//! A file the person opens or saves is written out from where its bytes are kept
//! ([`Disk::write_file`]); what an earlier run wrote out goes as the disk starts
//! ([`Disk::empty`]), before anything is written. A composer answering a message, or going on
//! with a draft written elsewhere, starts from the message's text and files ([`Disk::original`]).
//!
//! The logos of the domains people write from are kept beside the mail, so a logo the web gave is
//! shown at once the next time: read back with [`Disk::recall_logo`], written with
//! [`Disk::keep_logo`], and all forgotten with [`Disk::clear_logos`].
//!
//! The person's chats with the assistant are kept there too, about the mail beside them: handed
//! over with the mail as the file opens ([`Loaded::chats`]), and written as they change
//! ([`Disk::keep_chats`]). Chats that can't be read are let go, as calendars are.
//!
//! A file that couldn't be opened is left as it was. The person can have it opened again
//! ([`Disk::open`]), or set aside, its files moved into a backup, and a new one opened in its
//! place ([`Disk::start_over`]).
//!
//! A message goes to its server once the disk has it on its way ([`Disk::note`]), so that one Ore is
//! cut off in the middle of never goes again as if it hadn't left.
//!
//! A save that fails (a disk full or failing) is kept, and tried again with the next save, the
//! later records standing over its own; until then, a body it holds is read from it. A save that
//! removes an account is followed by a scrub of the file ([`Database::scrub`]), so nothing of its
//! mail can be read back from it. The file says while one is owed: one that fails, or that a quit
//! cuts off, is tried again when the file closes and when it next opens. Closing
//! ([`Disk::close`]) saves the last changes and waits for the file to close, the one time the
//! window waits on the disk: the app is going, and what isn't written then is lost.

use std::collections::HashSet;
use std::io::{self, Write as _};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use ore_ai::{AskId, ChatChange, KeptChat};
use ore_calendar::store::{CalendarChanges, CalendarStore};
use ore_core::avatar::Kept;
use ore_core::search::{BodyHits, excerpt};
use ore_core::{Body, Changes, InlineImage, MailStore, MessageId, OutboxId, OutgoingAttachment};
use ore_feature_composer::{ComposerId, Original};
use ore_feature_message_list::{BodySearch, ExcerptRequest};
use ore_mime::content_id;
use ore_mime::enclosing::enclosable;
use ore_mime::printout::{self, Printout};
use ore_mime::text::quotable_text;
use ore_store::Database;

use super::files::{self, FileRef, TransferId};
use super::mail::Unopened;
use super::random::random_number;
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
    /// What the file holds, worked out: the stores to put in place of the empty ones the window
    /// opened with.
    Loaded(Box<Loaded>),
    /// The mail file couldn't be opened, and is as it was.
    Unopened(Unopened),
    /// Mail can't be kept at all: why, as a sentence.
    Failed(String),
    /// A save failed, why; it's tried again with the next one. Said once, when saving starts to
    /// fail, not again for every save that fails after it.
    SaveFailed(String),
    /// These messages may go to their servers: all sent before is dealt with, that they are on their
    /// way too.
    Noted(Vec<OutboxId>),
    /// A message's body: `None` where none was saved.
    Body(MessageId, Result<Option<Body>, String>),
    /// Of the messages asked about, those with no body here, in the order asked.
    WithoutBodies(Result<Vec<MessageId>, String>),
    /// The bodies holding what a search looks for.
    Found(BodySearch, Result<BodyHits, String>),
    /// The excerpts a request asked for, one for each of its messages: `None` where the body
    /// doesn't hold the words.
    Excerpts(ExcerptRequest, Result<Vec<Option<String>>, String>),
    /// A file written out for a transfer: false when its bytes aren't on this computer.
    Written(TransferId, Result<bool, String>),
    /// A message's calendar file, for its invitation: `None` where its bytes aren't on this
    /// computer.
    Invitation(MessageId, Result<Option<Arc<[u8]>>, String>),
    /// The files a request of the assistant's reads, in the order asked: `None` for each whose
    /// bytes aren't on this computer, or couldn't be read.
    Files(AskId, Vec<Option<Arc<[u8]>>>),
    /// What a composer starts from: the text and files of the message it answers or goes on with.
    Original(ComposerId, Original),
    /// What an earlier run kept of a domain's logo: `None` where nothing was, or it couldn't be
    /// read, and the web is to be asked.
    Logo(String, Option<Kept>),
    /// Everything sent before closing is done, and the file is closed.
    Closed,
}

/// What the file holds, worked out.
pub(crate) struct Loaded {
    /// The mail, its conversations and lists.
    pub(crate) mail: MailStore,
    /// The calendars, their events and the changes on their way to their services.
    pub(crate) calendars: CalendarStore,
    /// Why the calendars kept couldn't be read, when they couldn't, as a sentence: they were let
    /// go, and `calendars` is empty, for each to be read again from its service.
    pub(crate) calendars_unread: Option<String>,
    /// The person's chats with the assistant, in no order of their own.
    pub(crate) chats: Vec<KeptChat>,
    /// Why the chats kept couldn't be read, when they couldn't, as a sentence: they were let go,
    /// and `chats` is empty.
    pub(crate) chats_unread: Option<String>,
}

/// The window's side of the disk thread.
pub(crate) struct Disk {
    /// Where jobs go, until the disk is closed or its thread is found stopped.
    jobs: Option<Sender<Job>>,
    /// The thread's answers come in here; the disk also answers itself through `answers` when
    /// the thread can't.
    answers: Sender<Done>,
    finished: Receiver<Done>,
    /// The messages that wait to go to their servers for the disk to have them on their way.
    noting: Vec<OutboxId>,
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
    Save(Box<Changes>, CalendarChanges),
    /// Say that these messages, on their way in what was saved before, may go.
    Note(Vec<OutboxId>),
    Body(MessageId),
    /// Say which of these messages have no body here.
    WithoutBodies(Vec<MessageId>),
    /// Read `message`'s calendar file `part`, for its invitation.
    Invitation {
        message: MessageId,
        part: String,
    },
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
    /// Write the page that prints `printout`, of `messages`, out to `to`, for transfer `id`.
    Print {
        id: TransferId,
        printout: Box<Printout>,
        messages: Vec<MessageId>,
        to: PathBuf,
    },
    /// Read `files` whole, for the assistant's request `ask`.
    Files {
        ask: AskId,
        files: Vec<FileRef>,
    },
    /// Read a message for composer `composer`.
    Original(ComposerId, OriginalWanted),
    /// Remove these folders of files written out, and what they hold.
    Empty(Vec<PathBuf>),
    /// Read back what was kept of a domain's logo.
    RecallLogo(String),
    /// Keep what the web said of a domain's logo.
    KeepLogo {
        domain: String,
        kept: Kept,
    },
    /// Forget every logo kept.
    ClearLogos,
    /// Keep the chats with the assistant that changed, and forget those that are gone.
    Chats(Vec<ChatChange>),
    Close,
}

/// A message to read for a composer to start from.
pub(crate) struct OriginalWanted {
    pub(crate) message: MessageId,
    /// The Content-IDs, normalized, of the files it lists: those Ore shows in its page go with the
    /// files or not at all.
    pub(crate) listed: HashSet<String>,
    /// The files to read with it.
    pub(crate) files: Vec<FileWanted>,
}

/// A file of a message to read whole for a composer: its part, and the name and type it goes out
/// under.
pub(crate) struct FileWanted {
    pub(crate) part: String,
    pub(crate) name: String,
    pub(crate) mime_type: String,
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
            unsaved_calendars: CalendarChanges::default(),
            answers: answers.clone(),
            wake,
            finds: finds.clone(),
        };
        let mut disk = Self { jobs: Some(jobs), answers, finished, noting: Vec::new(), finds };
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

    /// Writes what changed in the mail and in the calendars, after everything sent before them.
    /// Nothing goes when neither changed.
    pub(crate) fn save(&mut self, mail: Changes, calendars: CalendarChanges) {
        if !mail.is_empty() || !calendars.is_empty() {
            self.send(Job::Save(Box::new(mail), calendars));
        }
    }

    /// Says when `going`, messages whose servers are to have them, may go to them: once what was
    /// saved before, that they are on their way, is written. It comes as [`Done::Noted`], and does
    /// where that couldn't be written too: the person is told of it ([`Done::SaveFailed`]), and a
    /// full disk keeps no one from sending mail. False when the disk can't take it: it is closed, or
    /// its thread stopped.
    pub(crate) fn note(&mut self, going: Vec<OutboxId>) -> bool {
        let sent = self.send(Job::Note(going.clone()));
        if sent {
            self.noting.extend(going);
        }
        sent
    }

    /// Whether messages wait for the disk to have them on their way.
    pub(crate) fn is_noting(&self) -> bool {
        !self.noting.is_empty()
    }

    /// The messages that may go now that the disk has them on their way, those waiting for it given
    /// until `deadline`: Ore is closing, and no one waits for anything else it finishes meanwhile.
    pub(crate) fn noted_by(&mut self, deadline: Instant) -> Vec<OutboxId> {
        let mut noted = Vec::new();
        while self.is_noting()
            && let Some(left) = deadline.checked_duration_since(rune::time::now())
            && let Ok(done) = self.finished.recv_timeout(left)
        {
            if let Done::Noted(going) = done {
                self.noting.retain(|id| !going.contains(id));
                noted.extend(going);
            }
        }
        noted
    }

    /// Reads `message`'s body; it comes as [`Done::Body`].
    pub(crate) fn body(&mut self, message: MessageId) {
        self.send(Job::Body(message));
    }

    /// Finds which of `messages` have no body here; they come as [`Done::WithoutBodies`]. False
    /// when the thread is gone, and no answer will come.
    pub(crate) fn without_bodies(&mut self, messages: Vec<MessageId>) -> bool {
        self.send(Job::WithoutBodies(messages))
    }

    /// Reads `message`'s calendar file `part`, from what was saved before it; it comes as
    /// [`Done::Invitation`].
    pub(crate) fn invitation(&mut self, message: MessageId, part: String) {
        self.send(Job::Invitation { message, part });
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

    /// Writes the page that prints `printout`, of `messages`, out to `to`, with their bodies as
    /// they are here; answers as [`Done::Written`] for `id`. False when the disk can't take it.
    pub(crate) fn print(
        &mut self,
        id: TransferId,
        printout: Box<Printout>,
        messages: Vec<MessageId>,
        to: PathBuf,
    ) -> bool {
        self.send(Job::Print { id, printout, messages, to })
    }

    /// Reads `files` whole, from what was saved before, for the assistant's request `ask`; they
    /// come as [`Done::Files`]. False when the disk can't take it: it is closed, or its thread
    /// stopped.
    pub(crate) fn read_files(&mut self, ask: AskId, files: Vec<FileRef>) -> bool {
        self.send(Job::Files { ask, files })
    }

    /// Reads what `wanted` asks of a message, from what was saved before, for composer
    /// `composer`; it comes as [`Done::Original`]. What can't be read is left out of it, for the
    /// composer to say. False when the disk can't take it: it is closed, or its thread stopped.
    pub(crate) fn original(&mut self, composer: ComposerId, wanted: OriginalWanted) -> bool {
        self.send(Job::Original(composer, wanted))
    }

    /// Removes `folders`, of files an earlier run wrote out, before the disk writes any more.
    pub(crate) fn empty(&mut self, folders: Vec<PathBuf>) {
        self.send(Job::Empty(folders));
    }

    /// Reads back what an earlier run kept of `domain`'s logo; it comes as [`Done::Logo`].
    pub(crate) fn recall_logo(&mut self, domain: String) {
        self.send(Job::RecallLogo(domain));
    }

    /// Keeps what the web said of `domain`'s logo, for the next run, in place of what was.
    pub(crate) fn keep_logo(&mut self, domain: String, kept: Kept) {
        self.send(Job::KeepLogo { domain, kept });
    }

    /// Forgets every logo kept: they are fetched again as they are next shown.
    pub(crate) fn clear_logos(&mut self) {
        self.send(Job::ClearLogos);
    }

    /// Writes what became of the person's chats with the assistant: each kept as it now is, or
    /// forgotten. Nothing goes when none changed.
    pub(crate) fn keep_chats(&mut self, changes: Vec<ChatChange>) {
        if !changes.is_empty() {
            self.send(Job::Chats(changes));
        }
    }

    /// What the disk finished since the last look.
    pub(crate) fn finished(&mut self) -> impl Iterator<Item = Done> {
        let Self { finished, noting, .. } = self;
        finished.try_iter().inspect(|done| {
            if let Done::Noted(going) = done {
                noting.retain(|id| !going.contains(id));
            }
        })
    }

    /// Writes the stores' final changes and closes the file, waiting up to [`CLOSE_WAIT`] for
    /// that: a disk that hangs mustn't keep the app from quitting. Nothing is sent after; closing
    /// again does nothing.
    pub(crate) fn close(&mut self, mail: Changes, calendars: CalendarChanges) {
        self.save(mail, calendars);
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

    /// The thread is gone: nothing more can be sent, and the window hears `why`. No message waits
    /// for it any more.
    fn stopped(&mut self, why: String) {
        self.jobs = None;
        // The receiving end is this disk's own, so it is there to take them.
        self.answers.send(Done::Failed(why)).ok();
        if self.is_noting() {
            self.answers.send(Done::Noted(self.noting.clone())).ok();
        }
    }
}

/// The disk thread's side: the database once open, and the changes a failed save left.
struct Keeper {
    database: Option<Database>,
    unsaved: Changes,
    unsaved_calendars: CalendarChanges,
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
            Job::Save(mail, calendars) => self.save(*mail, calendars),
            Job::Note(going) => self.answer(Done::Noted(going)),
            Job::Body(message) => {
                let body = self.body(message);
                self.answer(Done::Body(message, body));
            }
            Job::WithoutBodies(messages) => {
                let without = self.without_bodies(messages);
                self.answer(Done::WithoutBodies(without));
            }
            Job::Invitation { message, part } => {
                let bytes = self.file(message, &part).map_err(|err| err.to_string());
                self.answer(Done::Invitation(message, bytes));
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
            Job::Print { id, printout, messages, to } => {
                let bodies: Vec<Option<Body>> =
                    messages.iter().map(|&message| self.body(message).ok().flatten()).collect();
                let nonce = format!("{:032x}", random_number());
                let page = printout::page(&printout, &bodies, &nonce);
                let written = files::write_whole(&to, |out| out.write_all(page.as_bytes()).map(|()| true));
                self.answer(Done::Written(id, written.map_err(|err| err.to_string())));
            }
            Job::Files { ask, files } => {
                let read = files.iter().map(|file| self.file(file.message, &file.part).ok().flatten()).collect();
                self.answer(Done::Files(ask, read));
            }
            Job::Original(composer, wanted) => {
                let original = self.original(wanted);
                self.answer(Done::Original(composer, original));
            }
            Job::Empty(folders) => files::empty(&folders),
            Job::RecallLogo(domain) => {
                let kept = self.recall_logo(&domain);
                self.answer(Done::Logo(domain, kept));
            }
            Job::KeepLogo { domain, kept } => self.keep_logo(&domain, &kept),
            Job::ClearLogos => self.clear_logos(),
            Job::Chats(changes) => self.keep_chats(&changes),
            Job::Close => {
                self.scrub();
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
                Ok((database, loaded)) => {
                    self.database = Some(database);
                    self.answer(Done::Loaded(Box::new(loaded)));
                    // One a quit cut off, after the window has its mail.
                    self.scrub();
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

    /// Writes what changed with any a failed save left: the mail all in one, the calendars all in
    /// another; then, when they removed an account and all is written, scrubs the file. Without a
    /// database (it couldn't be opened, which the window was told) there is nowhere to write them.
    fn save(&mut self, mail: Changes, calendars: CalendarChanges) {
        let Some(database) = &mut self.database else { return };
        let failing = !self.unsaved.is_empty() || !self.unsaved_calendars.is_empty();
        self.unsaved.merge(mail);
        self.unsaved_calendars.merge(calendars);
        let removing = self.unsaved.removed_accounts().next().is_some();
        let mut failed = None;
        if !self.unsaved.is_empty() {
            match database.save(&self.unsaved) {
                Ok(()) => self.unsaved = Changes::default(),
                Err(err) => failed = Some(err),
            }
        }
        if !self.unsaved_calendars.is_empty() {
            match database.save_calendars(&self.unsaved_calendars) {
                Ok(()) => self.unsaved_calendars = CalendarChanges::default(),
                Err(err) => failed = failed.or(Some(err)),
            }
        }
        match failed {
            None if removing => self.scrub(),
            Some(err) if !failing => self.answer(Done::SaveFailed(err.to_string())),
            _ => {}
        }
    }

    /// Scrubs the file when it is owed a scrub ([`Database::scrub_due`]). One that fails stays
    /// owed, and no one is told: the account and its mail are gone from the window, and what the
    /// file still keeps of them is cleared on the next try.
    fn scrub(&mut self) {
        if let Some(database) = &mut self.database
            && database.scrub_due().unwrap_or(false)
        {
            database.scrub().ok();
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

    /// Of `messages`, those with a body neither in a save still to be written nor in the file.
    fn without_bodies(&self, messages: Vec<MessageId>) -> Result<Vec<MessageId>, String> {
        let unsaved: Vec<MessageId> =
            messages.into_iter().filter(|&message| self.unsaved.body(message).is_none()).collect();
        let Some(database) = &self.database else { return Ok(unsaved) };
        database.without_bodies(&unsaved).map_err(|err| err.to_string())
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

    /// What a composer starts from, as `wanted` asks: a message's text, plain with its quotes
    /// marked, its HTML with the pictures that shows, and its files. A body or a file that isn't
    /// here, or can't be read, is left out.
    fn original(&self, wanted: OriginalWanted) -> Original {
        let OriginalWanted { message, listed, files } = wanted;
        let body = self.body(message).ok().flatten();
        let mut original = Original::default();
        if let Some(body) = body {
            original.text = Some(quotable_text(body.text.as_deref(), body.html.as_deref()).into_owned());
            original.html = body.html.as_deref().and_then(|html| enclosable(html, &listed));
            let shown = original.html.as_deref().map(content_id::referenced).unwrap_or_default();
            let named = body
                .images
                .into_iter()
                .map(|image| InlineImage { content_id: content_id::plain(&image.content_id).into_owned(), ..image });
            original.images = named.filter(|image| shown.contains(&image.content_id)).collect();
        }
        for file in files {
            match self.file(message, &file.part) {
                Ok(Some(data)) => {
                    original.files.push(OutgoingAttachment { name: file.name, mime_type: file.mime_type, data });
                }
                Ok(None) | Err(_) => original.missing.push(file.name),
            }
        }
        original
    }

    /// The bytes of `message`'s file `part`: from a save still to be written, else from the file.
    /// `None` when neither holds it.
    fn file(&self, message: MessageId, part: &str) -> Result<Option<Arc<[u8]>>, ore_store::Error> {
        if let Some(data) = self.unsaved.file(message, part) {
            return Ok(Some(Arc::clone(data)));
        }
        let Some(database) = &self.database else { return Ok(None) };
        let mut data = Vec::new();
        Ok(database.write_file(message, part, &mut data)?.then(|| data.into()))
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

    /// What was kept of `domain`'s logo. Logos are a convenience kept beside the mail: one that
    /// can't be read is as good as none, and is fetched again.
    fn recall_logo(&self, domain: &str) -> Option<Kept> {
        self.database.as_ref()?.logo(domain).ok().flatten()
    }

    /// Keeps `kept` for `domain`. One that can't be written is fetched again by the next run;
    /// the person hears of a failing disk from the mail that couldn't be saved.
    fn keep_logo(&mut self, domain: &str, kept: &Kept) {
        if let Some(database) = &mut self.database {
            database.keep_logo(domain, kept).ok();
        }
    }

    /// Forgets every logo kept. Ones that can't be removed stand until they're next checked.
    fn clear_logos(&mut self) {
        if let Some(database) = &mut self.database {
            database.clear_logos().ok();
        }
    }

    /// Writes what became of the chats. Chats that can't be written are as the file last had
    /// them the next time it opens; the person hears of a failing disk from the mail that
    /// couldn't be saved.
    fn keep_chats(&mut self, changes: &[ChatChange]) {
        if let Some(database) = &mut self.database {
            database.save_chats(changes).ok();
        }
    }

    fn answer(&self, done: Done) {
        // Sending fails only once the window has gone, and with it anyone to wake.
        if self.answers.send(done).is_ok() {
            self.wake.wake();
        }
    }
}

/// Opens the file at `path` and restores the stores it holds.
fn load(path: &Path) -> Result<(Database, Loaded), String> {
    // Opening changes nothing that isn't Ore's own (a newer Ore's file, another program's), and
    // saying so spares the person a worry.
    let couldnt = |why: &dyn std::fmt::Display| {
        format!("Ore couldn’t open {}: {why}. Ore left the file as it was.", path.display())
    };
    let mut database = Database::open(path).map_err(|err| couldnt(&err))?;
    let saved = database.load().map_err(|err| couldnt(&err))?;
    let mail = MailStore::restore(saved).map_err(|err| couldnt(&format!("it holds mail that can’t be: {err}")))?;
    let (calendars, calendars_unread) = match database.load_calendars() {
        Ok(saved) => (CalendarStore::load(saved), None),
        Err(err) => (CalendarStore::new(), Some(let_calendars_go(&mut database, &err))),
    };
    let (chats, chats_unread) = match database.chats() {
        Ok(chats) => (chats, None),
        Err(err) => (Vec::new(), Some(let_chats_go(&mut database, &err))),
    };
    Ok((database, Loaded { mail, calendars, calendars_unread, chats, chats_unread }))
}

/// Lets go of the chats with the assistant `database` keeps, which can't be read, `err` saying
/// why. What to tell the person of it.
fn let_chats_go(database: &mut Database, err: &ore_store::Error) -> String {
    // Should they stay, the next run finds them as unreadable and lets them go then.
    database.clear_chats().ok();
    format!(
        "Ore couldn’t read the chats with the assistant it kept ({err}), so it let them go. Your mail is as it was."
    )
}

/// Lets go of the calendars `database` keeps, which can't be read, `err` saying why, for each to
/// be read again from its service. What to tell the person of it.
fn let_calendars_go(database: &mut Database, err: &ore_store::Error) -> String {
    // Should they stay, the next run finds them as unreadable and tries again; until then, what
    // is read again stands over them.
    database.clear_calendars().ok();
    format!(
        "Ore couldn’t read the calendars it kept ({err}), so it reads them again from their services. \
         Any change to an event not yet sent to them is lost."
    )
}

#[cfg(test)]
mod tests;
