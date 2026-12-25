//! The mail and the calendars on disk, kept by a thread of its own so no read or write holds up a
//! frame.
//!
//! The window works from the [`MailStore`] and the [`CalendarStore`] in memory. After each frame
//! what changed in them goes to the disk thread to be written ([`Disk::save`]), and a body the
//! reader opens is read from there ([`Disk::body`]). The thread does its jobs one at a time, in the
//! order they were sent, so a body asked for after it was saved is always found.
//!
//! The calendars are kept in the mail's file, apart from the mail: what can't be read of them is let
//! go as the file opens, to be read again from their services, and the rest and the mail open as
//! ever ([`Loaded::calendars_unread`]).
//!
//! Search asks the disk for the bodies that hold its words ([`Disk::find`]), and for excerpts of
//! where they hold them ([`Disk::excerpts`]). A find the window asked for again before its turn
//! came is skipped: the window waits only on the last.
//!
//! A file the person opens or saves, and the page that prints a conversation, are written out from
//! where their bytes are kept ([`files`](self::files)). A composer answering a message, or going on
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
//! One Ore at a time has the file open, for as long as it runs: two would each write their own mail over
//! the other's. One that finds it open waits a moment for the other to close it, then says so
//! ([`Done::InUse`]).
//!
//! A file that couldn't be opened is left as it was. The person can have it opened again
//! ([`Disk::open`]), or set aside, its files moved into a backup, and a new one opened in its
//! place ([`Disk::start_over`]).
//!
//! A message goes to its server once the disk has it on its way ([`Disk::note`]), so that one Ore is
//! cut off in the middle of never goes again as if it hadn't left.
//!
//! A save that fails (a disk full or failing) is kept, and tried again with the next save, the
//! later records standing over its own, or before it by the clock ([`SAVE_AGAIN`]), and once more
//! as the file closes; until then, a body it holds is read from it. A save that
//! removes an account is followed by a scrub of the file ([`Database::scrub`](ore_store::Database::scrub)), so nothing of its
//! mail can be read back from it. The file says while one is owed: one that fails, or that a quit
//! cuts off, is tried again when the file closes and when it next opens. Closing
//! ([`Disk::close`]) saves the last changes and waits for the file to close, the one time the
//! window waits on the disk: the app is going, and what isn't written then is lost.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use ore_ai::{AskId, ChatChange};
use ore_calendar::store::CalendarChanges;
use ore_core::avatar::Kept;
use ore_core::search::BodyHits;
use ore_core::{Body, Changes, MessageId, OutboxId};
use ore_feature_composer::{ComposerId, Original, Reads};
use ore_feature_message_list::{BodySearch, ExcerptRequest};
use ore_mime::printout::Printout;

use super::files::{FileRef, Folders, Out, TransferId, Written};
use super::mail::Unopened;
use super::wake::Wake;
use keeper::{Keeper, SaveAgain};
pub(crate) use opening::Loaded;

mod files;
mod keeper;
mod opening;

/// The longest closing waits for the last changes to be written.
const CLOSE_WAIT: Duration = Duration::from_secs(5);

/// How long after a save fails it is tried again: what stands in its way (a disk full, a backup
/// reading the file) may be gone by then, and each change made since is as unkept as those it holds.
const SAVE_AGAIN: Duration = Duration::from_secs(30);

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
    /// Another Ore has the mail file at this path open.
    InUse(PathBuf),
    /// Mail can't be kept at all: why, as a sentence.
    Failed(String),
    /// A save failed, why; it's tried again with the next one, and by the clock. Said once, when
    /// saving starts to fail, not again for every save that fails after it.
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
    /// What was made of a transfer's file.
    Written(TransferId, Result<Written, String>),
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

/// The window's side of the disk thread.
pub(crate) struct Disk {
    /// Where jobs go, until the disk is closed or its thread is found stopped.
    jobs: Option<Arc<Sender<Job>>>,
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
    /// Write what failed saves left: it is time to try again.
    SaveAgain,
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
    /// Write `file` out to `out`, for transfer `id`. Its message names it `content_id` where its
    /// page shows it.
    WriteFile {
        id: TransferId,
        file: FileRef,
        content_id: Option<String>,
        out: Out,
    },
    /// Write the page that prints `printout`, of `messages`, out to `out`, for transfer `id`.
    Print {
        id: TransferId,
        printout: Box<Printout>,
        messages: Vec<MessageId>,
        out: Out,
    },
    /// Read `files` whole, for the assistant's request `ask`.
    Files {
        ask: AskId,
        files: Vec<FileRef>,
    },
    /// Read a message for composer `composer`.
    Original(ComposerId, OriginalWanted),
    /// Clear out what earlier runs wrote into these folders.
    Tidy(Folders),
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
    pub(crate) reads: Reads,
    /// The Content-IDs, normalized, of the files it lists: those Ore shows in its page go with the
    /// files or not at all.
    pub(crate) listed: HashSet<String>,
    /// The files to read with it.
    pub(crate) files: Vec<FileWanted>,
    /// Whether it carries files its server lists only with the message whole, which isn't here yet.
    pub(crate) unlisted: bool,
    /// What each picture its page shows is called, by its Content-ID, normalized: one whose page goes
    /// no further goes as a file.
    pub(crate) pictures: HashMap<String, String>,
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
        Self::trying_again_after(SAVE_AGAIN, source, wake)
    }

    /// [`Disk::start`], a save that fails tried again after `again`.
    fn trying_again_after(again: Duration, source: Source, wake: Wake) -> Self {
        let (jobs, inbox) = mpsc::channel();
        let jobs = Arc::new(jobs);
        let (answers, finished) = mpsc::channel();
        let finds = Arc::new(AtomicU64::new(0));
        let again = SaveAgain::through(&jobs, again);
        let mut keeper = Keeper::new(again, answers.clone(), wake, finds.clone());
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
        finished.try_iter().inspect(|done| let_go_of_noted(noting, done))
    }

    /// The next thing the disk finishes, waited for until `deadline`: Ore is closing.
    pub(crate) fn finished_by(&mut self, deadline: Instant) -> Option<Done> {
        let left = deadline.checked_duration_since(rune::time::now())?;
        let done = self.finished.recv_timeout(left).ok()?;
        let_go_of_noted(&mut self.noting, &done);
        Some(done)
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

/// The messages `done` says may go wait for the disk no more.
fn let_go_of_noted(noting: &mut Vec<OutboxId>, done: &Done) {
    if let Done::Noted(going) = done {
        noting.retain(|id| !going.contains(id));
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
pub(super) use tests::HeldUp;
