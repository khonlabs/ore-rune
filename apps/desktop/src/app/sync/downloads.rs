//! Downloading whole messages from an account's server, beside its syncing: the bodies the reader
//! shows and the messages composers answer, and those of new mail fetched ahead. An account's
//! downloads have a worker and a session of their own, so a message opened never waits behind a
//! long sync. The worker downloads one message at a time, those wanted now before those fetched
//! ahead, and reads each into what the store keeps of it, off the window's thread. Each message
//! asked for comes back downloaded, or with why it couldn't be, so nothing waits for it forever.
//! Fetching ahead, which no one waits for, stops where its server can't be reached and goes on
//! from there once sync has reached it since.
//!
//! A message's source, as its server keeps it, downloads the same way, before any body: for the
//! person to save it, or forward it as a file ([`Sourced`]). It is handed back as it came, never
//! kept.

use std::collections::VecDeque;
use std::io;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, TryRecvError};

use ore_core::{
    Attachments, Body, MailStore, MailboxRole, Message, MessageId, RemoteRef, ServerError, StoreError, Timestamp,
};
use ore_mime::message::{Content, File, ParsedMessage};
use ore_sync::Session;
use ore_ui::format;

use super::{Stopped, reached_since};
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
    /// The message the worker is downloading, and whether whole or its source.
    busy: Option<(MessageId, Kind)>,
    /// The sources waiting, which the person waits for: before any body.
    sources: VecDeque<MessageId>,
    /// Waiting for the reader, the latest asked first.
    now: VecDeque<MessageId>,
    /// Then those fetched ahead, in the order they were given.
    ahead: VecDeque<MessageId>,
    /// When fetching ahead last met its server out of reach, until sync has reached it since: none
    /// of `ahead` is asked for meanwhile.
    cut_off: Option<Timestamp>,
}

/// What of a message the worker downloads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// The message whole, read into what the store keeps, for whoever wants it.
    Whole(Wanted),
    /// Its source, as its server keeps it, handed back as it came.
    Source,
}

/// A message for the worker to download: Ore's id for it, its server's name for it, and what of it.
struct Download {
    message: MessageId,
    reference: RemoteRef,
    kind: Kind,
}

/// What came of downloading a message: what it says, read, or its source; or why its server
/// didn't give it.
enum Read {
    Whole { message: MessageId, content: Result<Content, ServerError> },
    Source { message: MessageId, source: Result<Vec<u8>, ServerError> },
}

/// A message's source downloaded: its bytes, or why they couldn't be had.
#[derive(Debug)]
pub(crate) struct Sourced {
    pub message: MessageId,
    pub source: Result<Arc<[u8]>, String>,
}

/// What a look at the downloads found finished.
#[derive(Debug, Default)]
pub(super) struct Finished {
    pub downloaded: Vec<Downloaded>,
    pub sourced: Vec<Sourced>,
}

/// A message downloaded, as the reader takes it: its body, or why it couldn't be had.
#[derive(Debug)]
pub(crate) struct Downloaded {
    pub message: MessageId,
    pub body: Result<Body, ServerError>,
}

impl Downloads {
    /// Downloads through `session`, held by a worker of their own, which wakes the window through
    /// `wake` each time it is done with a message, and as it ends.
    pub(super) fn start(session: Box<dyn Session>, wake: &Wake) -> io::Result<Self> {
        #[expect(clippy::redundant_closure, reason = "a boxed session's lifetime doesn't coerce in a bound")]
        let (jobs, done) = serve("ore-download", session, wake, |session, wanted| download(session, wanted))?;
        let (now, ahead, sources) = (VecDeque::new(), VecDeque::new(), VecDeque::new());
        Ok(Self { jobs, done, busy: None, sources, now, ahead, cut_off: None })
    }

    /// Whether nothing is downloading, nor waiting for its turn alone.
    pub(super) fn is_idle(&self) -> bool {
        let ahead = self.ahead.is_empty() || self.cut_off.is_some();
        self.busy.is_none() && self.sources.is_empty() && self.now.is_empty() && ahead
    }

    /// Downloads `message`'s source, before any body. It starts at the next [`poll`](Self::poll).
    pub(super) fn want_source(&mut self, message: MessageId) {
        if self.busy != Some((message, Kind::Source)) && !self.sources.contains(&message) {
            self.sources.push_back(message);
        }
    }

    /// Downloads `message` as `wanted`: for the reader before any fetched ahead, and before those
    /// it asked for earlier. It starts at the next [`poll`](Self::poll).
    pub(super) fn want(&mut self, message: MessageId, wanted: Wanted) {
        if matches!(self.busy, Some((busy, Kind::Whole(_))) if busy == message) {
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

    /// Takes in what the worker downloaded into `finished`, keeping each body in `store`, and hands
    /// it the next message, sync having last reached its server at `synced`. For each message
    /// downloaded: its body or its source, or why it couldn't be had. Once the worker has stopped,
    /// [`left`](Self::left) says what it leaves undone.
    pub(super) fn poll(
        &mut self,
        store: &mut MailStore,
        synced: Option<Timestamp>,
        finished: &mut Finished,
    ) -> Result<(), Stopped> {
        self.cut_off = self.cut_off.filter(|&at| !reached_since(at, synced, format::now()));
        loop {
            match self.done.try_recv() {
                Ok(Read::Whole { message, content }) => {
                    let wanted = self.busy.take().map(|(_, kind)| kind);
                    if wanted == Some(Kind::Whole(Wanted::Ahead)) && content.as_ref().is_err_and(ServerError::stops_all)
                    {
                        self.ahead.push_front(message);
                        self.cut_off = Some(format::now());
                    }
                    finished.downloaded.push(keep(store, message, content));
                }
                Ok(Read::Source { message, source }) => {
                    self.busy = None;
                    let source = source.map(Arc::from).map_err(|why| why.to_string());
                    finished.sourced.push(Sourced { message, source });
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Err(Stopped),
            }
        }
        self.hand_over(store, finished)
    }

    /// What the reader, a composer or the person is left waiting for once the worker has stopped,
    /// each said in `finished` with `why`.
    pub(super) fn left(self, why: &ServerError, finished: &mut Finished) {
        let mut sources: Vec<MessageId> = self.sources.into();
        let mut bodies: Vec<MessageId> = self.now.into();
        match self.busy {
            Some((message, Kind::Source)) => sources.push(message),
            Some((message, Kind::Whole(_))) => bodies.push(message),
            None => {}
        }
        finished.sourced.extend(sources.into_iter().map(|message| Sourced { message, source: Err(why.to_string()) }));
        finished.downloaded.extend(bodies.into_iter().map(|message| Downloaded { message, body: Err(why.clone()) }));
    }

    /// The message whose turn it is, and what of it to download.
    fn next(&mut self) -> Option<(MessageId, Kind)> {
        if let Some(message) = self.sources.pop_front() {
            return Some((message, Kind::Source));
        }
        if let Some(message) = self.now.pop_front() {
            return Some((message, Kind::Whole(Wanted::Now)));
        }
        let ahead = if self.cut_off.is_none() { self.ahead.pop_front() } else { None };
        ahead.map(|message| (message, Kind::Whole(Wanted::Ahead)))
    }

    /// Hands the worker the next message waiting, when it is free: one its server still has. Those
    /// gone from it since, or from here, go to `finished`, with nothing to download.
    fn hand_over(&mut self, store: &MailStore, finished: &mut Finished) -> Result<(), Stopped> {
        while self.busy.is_none() {
            let Some((message, kind)) = self.next() else { break };
            let Some(copy) = store.server_copy(message) else {
                match kind {
                    Kind::Whole(_) => finished
                        .downloaded
                        .push(Downloaded { message, body: Err(ServerError::Refused(GONE.to_owned())) }),
                    Kind::Source => finished.sourced.push(Sourced { message, source: Err(GONE.to_owned()) }),
                }
                continue;
            };
            self.busy = Some((message, kind));
            if self.jobs.send(Download { message, reference: copy.reference.clone(), kind }).is_err() {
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
        Attachments::Listed(listed) | Attachments::Read(listed) => {
            listed.iter().map(|file| file.size).sum::<u64>() <= AHEAD_FILES
        }
        Attachments::Unlisted { files } => !files,
    }
}

/// Downloads a message through `session`: whole, read; or its source.
fn download(session: &mut dyn Session, job: Download) -> Read {
    let source = session.source(&job.reference);
    match job.kind {
        Kind::Whole(_) => {
            Read::Whole { message: job.message, content: source.map(|source| ParsedMessage::parse(&source).content()) }
        }
        Kind::Source => Read::Source { message: job.message, source },
    }
}

/// Keeps what `message`'s `content` says in `store`: the body for whoever waits for it, or why
/// there is none.
fn keep(store: &mut MailStore, message: MessageId, content: Result<Content, ServerError>) -> Downloaded {
    let body = match content {
        // Kept only while the message is still here: gone meanwhile, most likely, when it isn't.
        Ok(content) => take_whole(store, message, content)
            .map_err(|err| ServerError::Garbled(format!("Ore couldn’t keep it: {err}."))),
        Err(why) => Err(why),
    };
    Downloaded { message, body }
}

/// Keeps `message`'s `content`, read whole: its body, the files it carries, and the bytes of each.
/// Its body. A draft the person went on with here meanwhile says more than its server's copy, and
/// stays as it is.
fn take_whole(store: &mut MailStore, message: MessageId, content: Content) -> Result<Body, StoreError> {
    let Content { body, attachments, files, preview: _ } = content;
    if store.draft(message).is_none() {
        store.set_body(message, body.clone())?;
        store.read_files(message, attachments)?;
        for File { part, data } in files {
            store.set_file(message, &part, data)?;
        }
    }
    Ok(body)
}

#[cfg(test)]
mod tests;
