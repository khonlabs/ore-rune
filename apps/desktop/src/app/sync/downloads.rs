//! Downloading whole messages from an account's server, beside its syncing: the bodies the reader
//! shows and the messages composers answer, and those of new mail fetched ahead. An account's
//! downloads have a worker and a session of their own, so a message opened never waits behind a
//! long sync. The worker downloads one message at a time, those wanted now before those fetched
//! ahead, and reads each into what the store keeps of it, off the window's thread. Each message
//! asked for comes back downloaded, or with why it couldn't be, so nothing waits for it forever.

use std::collections::VecDeque;
use std::io;
use std::sync::mpsc::{Receiver, Sender, TryRecvError};

use ore_core::{Attachments, Body, MailStore, MailboxRole, Message, MessageId, RemoteRef, ServerError, StoreError};
use ore_mime::message::{Content, File, ParsedMessage};
use ore_sync::Session;

use super::Stopped;
use crate::app::serving::serve;
use crate::app::wake::Wake;

/// How many messages new in a pass are fetched ahead at most: the rest download when shown.
const AHEAD: usize = 15;

/// Why a message waiting to download wasn't: it went from its server, or from here, meanwhile.
const GONE: &str = "It’s no longer on its server.";

/// The most bytes of files a message fetched ahead comes with: a larger one downloads when shown.
const AHEAD_FILES: u64 = 2 * 1024 * 1024;

/// Who wants a message downloaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Wanted {
    /// The reader, which shows it now, or a composer, which answers it.
    Now,
    /// No one yet: new mail, fetched ahead so that it opens at once, and offline.
    Ahead,
}

/// One account's downloads: the worker, and the messages waiting their turn.
pub(super) struct Downloads {
    jobs: Sender<Download>,
    done: Receiver<Read>,
    /// The message the worker is downloading.
    busy: Option<MessageId>,
    /// Waiting for the reader, the latest asked first.
    now: VecDeque<MessageId>,
    /// Then those fetched ahead, in the order they were given.
    ahead: VecDeque<MessageId>,
}

/// A message for the worker to download: Ore's id for it, and its server's name for it.
struct Download {
    message: MessageId,
    reference: RemoteRef,
}

/// What came of downloading a message: what it says, read, or why its server didn't give it.
struct Read {
    message: MessageId,
    content: Result<Content, ServerError>,
}

/// A message downloaded, as the reader takes it: its body, or why it couldn't be had.
#[derive(Debug)]
pub(crate) struct Downloaded {
    pub message: MessageId,
    pub body: Result<Body, String>,
}

impl Downloads {
    /// Downloads through `session`, held by a worker of their own, which wakes the window through
    /// `wake` each time it is done with a message, and as it ends.
    pub(super) fn start(session: Box<dyn Session>, wake: &Wake) -> io::Result<Self> {
        #[expect(clippy::redundant_closure, reason = "a boxed session's lifetime doesn't coerce in a bound")]
        let (jobs, done) = serve("ore-download", session, wake, |session, wanted| download(session, wanted))?;
        Ok(Self { jobs, done, busy: None, now: VecDeque::new(), ahead: VecDeque::new() })
    }

    /// Whether nothing is downloading or waiting to.
    pub(super) fn is_idle(&self) -> bool {
        self.busy.is_none() && self.now.is_empty() && self.ahead.is_empty()
    }

    /// Downloads `message` as `wanted`: for the reader before any fetched ahead, and before those
    /// it asked for earlier. It starts at the next [`poll`](Self::poll).
    pub(super) fn want(&mut self, message: MessageId, wanted: Wanted) {
        if self.busy == Some(message) {
            return;
        }
        match wanted {
            Wanted::Now => {
                self.now.retain(|waiting| *waiting != message);
                self.ahead.retain(|waiting| *waiting != message);
                self.now.push_front(message);
            }
            Wanted::Ahead if !self.now.contains(&message) && !self.ahead.contains(&message) => {
                self.ahead.push_back(message);
            }
            Wanted::Ahead => {}
        }
    }

    /// Takes in what the worker downloaded, keeping each in `store`, and hands it the next message.
    /// For each message downloaded: its body, or why it couldn't be had. Once the worker has
    /// stopped, [`left`](Self::left) says what it leaves undone.
    pub(super) fn poll(&mut self, store: &mut MailStore) -> Result<Vec<Downloaded>, Stopped> {
        let mut downloaded = Vec::new();
        loop {
            match self.done.try_recv() {
                Ok(done) => {
                    self.busy = None;
                    downloaded.push(keep(store, done));
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Err(Stopped),
            }
        }
        self.hand_over(store, &mut downloaded)?;
        Ok(downloaded)
    }

    /// The messages the reader or a composer is left waiting for once the worker has stopped.
    pub(super) fn left(self) -> impl Iterator<Item = MessageId> {
        self.busy.into_iter().chain(self.now)
    }

    /// Hands the worker the next message waiting, when it is free: one its server still has. Those
    /// gone from it since, or from here, go to `downloaded`, with nothing to download.
    fn hand_over(&mut self, store: &MailStore, downloaded: &mut Vec<Downloaded>) -> Result<(), Stopped> {
        while self.busy.is_none() {
            let Some(message) = self.now.pop_front().or_else(|| self.ahead.pop_front()) else { break };
            let Some(copy) = store.server_copy(message) else {
                downloaded.push(Downloaded { message, body: Err(GONE.to_owned()) });
                continue;
            };
            self.busy = Some(message);
            if self.jobs.send(Download { message, reference: copy.reference.clone() }).is_err() {
                return Err(Stopped);
            }
        }
        Ok(())
    }
}

/// Of `arrived`, the mail new to Ore in a pass, what to fetch ahead: at most [`AHEAD`], those in an
/// Inbox first, newest first, then the rest; none thrown away, nor any whose files are large, or of
/// a size its server didn't say.
pub(super) fn worth_fetching(store: &MailStore, arrived: &[MessageId]) -> Vec<MessageId> {
    let in_inbox = |message: &Message| {
        message.mailboxes.iter().any(|&id| store.mailbox(id).is_some_and(|mailbox| mailbox.role == MailboxRole::Inbox))
    };
    let mut worth: Vec<(bool, &Message)> = arrived
        .iter()
        .filter_map(|&id| store.message(id))
        .filter(|message| !store.is_discarded(message) && fetches_ahead(message))
        .map(|message| (in_inbox(message), message))
        .collect();
    worth.sort_by(|(a_in, a), (b_in, b)| b_in.cmp(a_in).then(b.received.cmp(&a.received)));
    worth.into_iter().take(AHEAD).map(|(_, message)| message.id).collect()
}

/// Whether `message` may be fetched ahead of being shown: its files, of a size its server said, come
/// to [`AHEAD_FILES`] at most. A larger one downloads when shown.
pub(super) fn fetches_ahead(message: &Message) -> bool {
    match &message.attachments {
        Attachments::Listed(listed) => listed.iter().map(|file| file.size).sum::<u64>() <= AHEAD_FILES,
        Attachments::Unlisted { files } => !files,
    }
}

/// Downloads a message whole through `session`, and reads it.
fn download(session: &mut dyn Session, job: Download) -> Read {
    let content = session.source(&job.reference).map(|source| ParsedMessage::parse(&source).content());
    Read { message: job.message, content }
}

/// Keeps what `read` says in `store`: the body for whoever waits for it, or why there is none.
fn keep(store: &mut MailStore, read: Read) -> Downloaded {
    let Read { message, content } = read;
    let body = match content {
        // Kept only while the message is still here: gone meanwhile, most likely, when it isn't.
        Ok(content) => take_whole(store, message, content).map_err(|err| format!("Ore couldn’t keep it: {err}.")),
        Err(why) => Err(why.to_string()),
    };
    Downloaded { message, body }
}

/// Keeps `message`'s `content`, read whole: its body, the files it carries where its server didn't
/// list them, and the bytes of each file listed (only those show). Its body.
fn take_whole(store: &mut MailStore, message: MessageId, content: Content) -> Result<Body, StoreError> {
    store.set_body(message, content.body.clone())?;
    store.list_files(message, content.attachments)?;
    let listed: Vec<File> =
        content.files.into_iter().filter(|file| store.attachment(message, &file.part).is_ok()).collect();
    for file in listed {
        store.set_file(message, &file.part, file.data)?;
    }
    Ok(content.body)
}

#[cfg(test)]
mod tests;
