//! Downloading whole messages from an account's server, beside its syncing: the bodies the reader
//! shows and the messages composers answer, those an earlier Ore read, read again, and new mail
//! fetched ahead. A worker with a session of its own downloads them, so a message opened never
//! waits behind a long sync: one at a time, in the order of [`queue`], each read into what the
//! store keeps of it off the window's thread. Each message someone waits for comes back downloaded,
//! or with why it couldn't be, so nothing waits for it forever. What no one waits for stops where its
//! server can't be reached, and goes on from there once sync has reached it since.
//!
//! A message's source, as its server keeps it, downloads the same way: for the person to save it,
//! or forward it as a file ([`Sourced`]). It is handed back as it came, never kept.
//!
//! A [long](LONG) message would hold up all that came after it for as long as it takes. So while
//! the worker is at one, what the person waits for passes it, through a second worker
//! ([`Passing`]). That one is there no longer than there is something to pass, as it holds a
//! connection more, and servers let an account have few at once. Where the server lets no more in,
//! what waits goes after the long message.

use std::io;
use std::sync::Arc;

use ore_core::{
    Account, AccountId, Attachments, Body, DraftVersion, MailStore, MailboxRole, Message, MessageId, RemoteRef,
    ServerError, StoreError, Timestamp,
};
use ore_mime::message::{Content, File, ParsedMessage};
use ore_sync::Session;
use ore_ui::format;

use super::reached_since;
use crate::app::serving::{Stopped, Worker, serve};
use crate::app::wake::Wake;
pub(crate) use queue::Wanted;
use queue::{Ask, Queue};

mod queue;

/// How many messages new in a pass are fetched ahead at most: the rest download when shown.
const AHEAD: usize = 15;

/// Why a message waiting to download wasn't: it went from its server, or from here, meanwhile.
const GONE: &str = "It’s no longer on its server.";

/// The most bytes a message has, as it was sent, for others to wait while it downloads: a longer
/// one takes more than a few seconds over a slow connection. It is passed by what the person waits
/// for, and never fetched ahead.
const LONG: u64 = 3 * 1024 * 1024;

/// One account's downloads: the messages waiting their turn, and the workers downloading.
pub(super) struct Downloads {
    account: AccountId,
    queue: Queue,
    /// What downloads everything, in turn.
    main: Lane,
    /// What passes a long message the main lane is at.
    passing: Passing,
    /// When the server last gave nothing, until sync has reached it since: what no one waits for
    /// isn't asked for meanwhile.
    cut_off: Option<Timestamp>,
    wake: Wake,
}

/// A worker with a session of its own, which downloads one message at a time.
struct Lane {
    worker: Worker<Download, Came>,
    /// The message it is downloading.
    at: Option<Ask>,
}

/// The second lane, for what the person waits for while the main one is at a long message.
enum Passing {
    /// There is nothing to pass, or nothing that may.
    Closed,
    Open(Lane),
    /// The server didn't let it in: what waits goes after the long message.
    TurnedAway,
}

/// A message for a worker to download: its server's name for it, which version of a draft it was
/// last said to be, and what of it.
struct Download {
    reference: RemoteRef,
    version: Option<DraftVersion>,
    wanted: Wanted,
}

/// A message as a worker hands it back.
enum Read {
    /// What it says, read.
    Whole(Content),
    /// Its source, as it came.
    Source(Vec<u8>),
}

/// What came of downloading a message: the message, or why its server didn't give it.
struct Came {
    /// What was asked.
    of: Download,
    read: Result<Read, ServerError>,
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
    /// `account`'s downloads through `session`, held by a worker of their own, which wakes the
    /// window through `wake` each time it is done with a message, and as it ends.
    pub(super) fn start(account: AccountId, session: Box<dyn Session>, wake: &Wake) -> io::Result<Self> {
        let main = Lane::start(session, wake)?;
        let (queue, wake) = (Queue::default(), wake.clone());
        Ok(Self { account, queue, main, passing: Passing::Closed, cut_off: None, wake })
    }

    /// Whether nothing is downloading, nor waiting for its turn alone.
    pub(super) fn is_idle(&self) -> bool {
        self.main.at.is_none() && self.passing.at().is_none() && !self.queue.has(self.may_go())
    }

    /// Which of those waiting may go: what someone waits for, and the rest where the server is in
    /// reach.
    fn may_go(&self) -> impl Fn(&Ask) -> bool + use<> {
        let in_reach = self.cut_off.is_none();
        move |ask| in_reach || ask.wanted.is_waited_for()
    }

    /// Whether any message shown already waits to be read again.
    pub(super) fn reads_again(&self) -> bool {
        self.queue.has(|ask| ask.wanted == Wanted::Again)
    }

    /// Of the messages waiting to be read again, only the `shown` go on waiting: each of the others
    /// is asked for as it is next shown.
    pub(super) fn read_again_only(&mut self, shown: &[MessageId]) {
        self.queue.take_all(|ask| ask.wanted == Wanted::Again && !shown.contains(&ask.message));
    }

    /// Downloads `message` as `wanted`. It starts at the next [`poll`](Self::poll).
    pub(super) fn want(&mut self, message: MessageId, wanted: Wanted) {
        let ask = Ask { message, wanted };
        let under_way = self.main.at.iter_mut().chain(self.passing.at_mut());
        match under_way.into_iter().find(|at| at.is_met_by(ask)) {
            Some(at) => at.wanted = at.wanted.min(wanted),
            None => self.queue.add(ask),
        }
    }

    /// Takes in what the workers downloaded into `finished`, keeping each body in `store`, and
    /// hands them the next messages, sync having last reached their server at `synced`, opening the
    /// second lane through a `session` more when it is needed. Once a worker has stopped,
    /// [`left`](Self::left) says what it leaves undone.
    pub(super) fn poll(
        &mut self,
        store: &mut MailStore,
        synced: Option<Timestamp>,
        session: impl FnOnce(&Account) -> Option<Box<dyn Session>>,
        finished: &mut Finished,
    ) -> Result<(), Stopped> {
        self.follow_successors(store);
        self.cut_off = self.cut_off.filter(|&at| !reached_since(at, synced, format::now()));
        if let Some((ask, came)) = self.main.take()? {
            match &came.read {
                Err(why) if why.stops_all() => self.cut_off(ask, why, finished),
                _ => self.take_in(store, ask, came, finished),
            }
        }
        if let Passing::Open(lane) = &mut self.passing
            && let Some((ask, came)) = lane.take()?
        {
            if came.read.as_ref().is_err_and(ServerError::stops_all) {
                // Not its last word: it may only let no more in than are in already. The message
                // is tried again in the main lane, which is.
                self.queue.add(ask);
                self.passing = Passing::TurnedAway;
            } else {
                self.take_in(store, ask, came, finished);
            }
        }
        self.go_on(store, finished)?;
        self.pass(store, session, finished)
    }

    /// Calls each message under way or waiting as `store` calls it now: whoever wants one that gave
    /// way to another wants that one.
    fn follow_successors(&mut self, store: &MailStore) {
        let under_way = self.main.at.iter_mut().chain(self.passing.at_mut());
        for ask in under_way.chain(self.queue.iter_mut()) {
            ask.message = store.goes_on_as(ask.message);
        }
    }

    /// Takes in what came of `ask`. A draft its server said is in another version meanwhile is asked
    /// for again: what came may be from before. So is a message its server didn't give by the name it
    /// had, which was moved meanwhile.
    fn take_in(&mut self, store: &mut MailStore, ask: Ask, came: Came, finished: &mut Finished) {
        let copy = store.server_copy(ask.message);
        let is_other = copy.is_some_and(|copy| copy.version != came.of.version);
        let is_moved = copy.is_some() && store.name_there(ask.message) != Some(&came.of.reference);
        match came.read {
            Ok(_) if is_other => self.queue.add(ask),
            Err(_) if is_moved => self.queue.add(ask),
            read => finished.take(store, ask, read),
        }
    }

    /// Each message someone is left waiting for once a worker has stopped, said in `finished` with
    /// `why`.
    pub(super) fn left(mut self, why: &ServerError, finished: &mut Finished) {
        let under_way = self.main.at.into_iter().chain(self.passing.at());
        for ask in under_way.chain(self.queue.take_all(|_| true)) {
            finished.fail(ask, why);
        }
    }

    /// The server gives nothing for now, for `why`, `ask` having met it so: what no one waits for
    /// waits until sync has reached it. What someone waits for is still tried, each in its turn,
    /// when one connection failed; a server that turned Ore away would turn away each alike, and
    /// hold it against the account.
    fn cut_off(&mut self, ask: Ask, why: &ServerError, finished: &mut Finished) {
        self.cut_off = Some(format::now());
        if ask.wanted.is_waited_for() {
            finished.fail(ask, why);
        } else {
            self.queue.put_back(ask);
        }
        if !matches!(why, ServerError::Unavailable(_)) {
            for ask in self.queue.take_all(|ask| ask.wanted.is_waited_for()) {
                finished.fail(ask, why);
            }
        }
    }

    /// Hands the main lane the next message waiting, when it is free.
    fn go_on(&mut self, store: &MailStore, finished: &mut Finished) -> Result<(), Stopped> {
        if self.main.at.is_some() {
            return Ok(());
        }
        let may_go = self.may_go();
        match next(&mut self.queue, store, may_go, finished) {
            Some((ask, download)) => self.main.give(ask, download),
            None => Ok(()),
        }
    }

    /// While the main lane is at a message that may be long, hands the second lane what may pass it:
    /// what the person waits for, unless it seems long itself and the message it would pass is
    /// waited for too.
    /// The lane opens for the first of them, and closes once there is nothing to pass.
    fn pass(
        &mut self,
        store: &MailStore,
        session: impl FnOnce(&Account) -> Option<Box<dyn Session>>,
        finished: &mut Finished,
    ) -> Result<(), Stopped> {
        if self.passing.at().is_some() {
            return Ok(());
        }
        let of = |ask: &Ask| store.message(ask.message);
        let Some(passed) = self.main.at.filter(|ask| of(ask).is_some_and(may_be_long)) else {
            self.passing = Passing::Closed;
            return Ok(());
        };
        let may_pass = |ask: &Ask| {
            ask.wanted.is_waited_for() && (!passed.wanted.is_waited_for() || of(ask).is_none_or(fetches_ahead))
        };
        if matches!(self.passing, Passing::Closed) && self.queue.has(may_pass) {
            let lane = store.account(self.account).and_then(session).map(|session| Lane::start(session, &self.wake));
            self.passing = match lane {
                Some(Ok(lane)) => Passing::Open(lane),
                Some(Err(_)) | None => Passing::TurnedAway,
            };
        }
        let Passing::Open(lane) = &mut self.passing else { return Ok(()) };
        match next(&mut self.queue, store, may_pass, finished) {
            Some((ask, download)) => lane.give(ask, download),
            None => Ok(()),
        }
    }
}

/// The next of `queue` that `may` go, and what to ask its server. One whose name there isn't known, or
/// is about to change, waits for it ([`MailStore::name_there`]). Those gone from their server since they
/// were asked for, or from here, go to `finished`, with nothing to download.
fn next(
    queue: &mut Queue,
    store: &MailStore,
    may: impl Fn(&Ask) -> bool,
    finished: &mut Finished,
) -> Option<(Ask, Download)> {
    let is_gone = |ask: &Ask| store.server_copy(ask.message).is_none();
    loop {
        let ask = queue.take(|ask| may(ask) && (is_gone(ask) || store.name_there(ask.message).is_some()))?;
        let copy = store.server_copy(ask.message).zip(store.name_there(ask.message));
        if let Some((copy, name)) = copy {
            let (reference, version) = (name.clone(), copy.version.clone());
            return Some((ask, Download { reference, version, wanted: ask.wanted }));
        }
        finished.fail(ask, &ServerError::Refused(GONE.to_owned()));
    }
}

impl Lane {
    fn start(session: Box<dyn Session>, wake: &Wake) -> io::Result<Self> {
        let worker =
            serve("ore-download", session, wake, |session, of: Download| Came { read: download(session, &of), of })?;
        Ok(Self { worker, at: None })
    }

    /// The message it was at and what came of it, once it is done.
    fn take(&mut self) -> Result<Option<(Ask, Came)>, Stopped> {
        let came = self.worker.take()?;
        Ok(came.and_then(|came| Some((self.at.take()?, came))))
    }

    /// Hands it `download`, for `ask`, being free.
    fn give(&mut self, ask: Ask, download: Download) -> Result<(), Stopped> {
        self.at = Some(ask);
        self.worker.hand(download)
    }
}

impl Passing {
    /// The message it is downloading.
    fn at(&self) -> Option<Ask> {
        match self {
            Self::Open(lane) => lane.at,
            Self::Closed | Self::TurnedAway => None,
        }
    }

    fn at_mut(&mut self) -> Option<&mut Ask> {
        match self {
            Self::Open(lane) => lane.at.as_mut(),
            Self::Closed | Self::TurnedAway => None,
        }
    }
}

impl Finished {
    /// Takes in what came of `ask`: a body is kept in `store`.
    fn take(&mut self, store: &mut MailStore, ask: Ask, read: Result<Read, ServerError>) {
        let message = ask.message;
        match read {
            Ok(Read::Whole(content)) => match keep(store, message, content) {
                Ok(body) => self.downloaded.push(Downloaded { message, body: Ok(body) }),
                Err(why) => self.fail(ask, &why),
            },
            Ok(Read::Source(source)) => self.sourced.push(Sourced { message, source: Ok(source.into()) }),
            Err(why) => self.fail(ask, &why),
        }
    }

    /// `ask` couldn't be had, for `why`: said when someone waits for it. One no one waits for may
    /// be here already, read by an earlier Ore, and is shown so.
    fn fail(&mut self, ask: Ask, why: &ServerError) {
        let message = ask.message;
        match ask.wanted {
            Wanted::Source => self.sourced.push(Sourced { message, source: Err(why.to_string()) }),
            Wanted::Now => self.downloaded.push(Downloaded { message, body: Err(why.clone()) }),
            Wanted::Again | Wanted::Ahead => {}
        }
    }
}

/// Of `arrived`, the mail new to Ore in a pass, what to fetch ahead: at most [`AHEAD`], those in an
/// Inbox first, newest first, then the rest; none thrown away, nor any that is long, or whose files
/// are of a size its server didn't say.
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

/// Whether `message` may be fetched ahead of being shown: it seems no [long](LONG) one, neither by
/// what its server says of its length nor by carrying files of unknown size. Others download when
/// shown.
pub(super) fn fetches_ahead(message: &Message) -> bool {
    match length(message) {
        Some(length) => length <= LONG,
        None => !message.has_files(),
    }
}

/// Whether `message` is [long](LONG), or may be for all its server said: one that lists no files of
/// a message may still know of pictures and files sent among its text.
fn may_be_long(message: &Message) -> bool {
    length(message).is_none_or(|length| length > LONG)
}

/// About how many bytes `message` downloads as: what its server says of it, else its files as they
/// are sent, four bytes for each three. None where neither is known.
fn length(message: &Message) -> Option<u64> {
    message.size.or_else(|| match &message.attachments {
        Attachments::Listed(listed) | Attachments::Read(listed) => {
            let files: u64 = listed.iter().map(|file| file.size).sum();
            Some(files.saturating_add(files / 3))
        }
        Attachments::Unlisted { .. } => None,
    })
}

/// Downloads a message through `session`: whole, read; or its source.
fn download(session: &mut dyn Session, job: &Download) -> Result<Read, ServerError> {
    let source = session.source(&job.reference)?;
    Ok(match job.wanted {
        Wanted::Source => Read::Source(source),
        Wanted::Now | Wanted::Again | Wanted::Ahead => Read::Whole(ParsedMessage::parse(&source).content()),
    })
}

/// Keeps what `message`'s `content` says in `store`: the body for whoever waits for it, or why
/// there is none.
fn keep(store: &mut MailStore, message: MessageId, content: Content) -> Result<Body, ServerError> {
    // Kept only while the message is still here: gone meanwhile, most likely, when it isn't.
    take_whole(store, message, content).map_err(|err| ServerError::Garbled(format!("Ore couldn’t keep it: {err}.")))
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
