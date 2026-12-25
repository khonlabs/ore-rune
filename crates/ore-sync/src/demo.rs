//! A mail server in memory: what the demo accounts sync with, and what sessions are tried against
//! in tests. It keeps mailboxes and messages as a real server does and answers in the same terms,
//! so everything above a session runs as it does with a real one.
//!
//! Each message is kept whole: its header, as syncs give it, and its source, as
//! [`Session::source`] gives it. The server is read as one scope, the whole account. Each change
//! to a message takes the next version, and the cursor is the version a sync has read up to: a sync
//! gives the messages changed since, oldest change first, a batch at a time. A cursor from past the
//! server's last version, one a server started afresh has never given, resets the scope. A server
//! with a [`window`](DemoServer::window) lists only its newest messages at first, and the rest
//! when read back ([`reading`]). It searches with its own simple search, as a real server does
//! ([`searching`]), and finds the rest of a conversation by the Message-IDs it names
//! ([`threads`]).
//!
//! Mail sent through it ([`DemoServer::transport`]) is filed in its Sent, as Gmail's is, and what
//! the account sends itself arrives in its Inbox; it goes nowhere else. A draft saved to it is
//! kept as a message of its own.
//!
//! A watch of it ([`DemoServer::watch`]) hears of each change made to it elsewhere: mail arriving,
//! and messages changed or deleted by another device. What Ore asks of it, it already knows. A
//! server made [`silent`](DemoServer::silent) says nothing, as one without IMAP IDLE.
//!
//! The demo accounts' calendars keep in step with a calendar service in memory of their own
//! ([`DemoCalendar`]).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

use ore_core::{
    Call, Change, ChangeSet, DraftSave, Flags, Header, MailboxRole, Placement, Receipt, RemoteMailbox, RemoteMailboxId,
    RemoteRef, SavedCopy, SearchHits, SearchPage, ServerError, ServerSearch, Survey, SyncScope, SyncState,
    ThreadSearch, Timestamp, Work, same_email,
};
use ore_mime::builder::Built;
use ore_mime::message::{HeaderSummary, ParsedMessage};
use ore_mime::{listing, part};

use crate::{Answered, SendError, Session, Sought, Transport};

mod calendar;
mod reading;
mod searching;
mod threads;
mod watch;

pub use calendar::{DemoCalendar, DemoCalendarSession};
pub use watch::DemoWatch;

/// How many messages one change set holds at most, unless the server is made with another size.
const BATCH: usize = 50;

/// A mail server in memory. Each handle is the same server: one gives sessions to the account's
/// worker ([`session`](Self::session)), another changes it as mail arriving and other devices do.
#[derive(Clone)]
pub struct DemoServer {
    server: Arc<Mutex<Server>>,
    /// Told each time the server changes from elsewhere, starts failing, or lets go of a message it
    /// held: what wakes its watches, and the sessions waiting for that message.
    changed: Arc<Condvar>,
}

/// A session with a [`DemoServer`].
pub struct DemoSession {
    server: Arc<Mutex<Server>>,
    changed: Arc<Condvar>,
}

/// A message's source a [`DemoServer`] holds back ([`DemoServer::hold`]): it comes once this goes.
#[must_use]
pub struct DemoHold {
    server: DemoServer,
    reference: RemoteRef,
}

/// What sends mail through a [`DemoServer`].
pub struct DemoTransport {
    server: Arc<Mutex<Server>>,
}

struct Server {
    mailboxes: Vec<RemoteMailbox>,
    /// Every message, by its name.
    messages: HashMap<RemoteRef, Kept>,
    /// Each message by the version it last changed at.
    changed: BTreeMap<u64, RemoteRef>,
    /// The version of the last change.
    version: u64,
    /// The messages it won't change or delete.
    protected: HashSet<RemoteRef>,
    /// The messages whose source it holds back.
    held: HashSet<RemoteRef>,
    /// The account's own address, which mail sent to arrives in its Inbox.
    address: Option<String>,
    /// What every call meets while it can't be reached or turns Ore away.
    failure: Option<ServerError>,
    /// How many calls it has been asked, done or not.
    calls: usize,
    /// How many times it has changed from elsewhere: what its watches hear of.
    outside: u64,
    /// Whether it never says what changes on it.
    silent: bool,
    batch: usize,
    /// How many of its newest messages a first read lists, when not all of them.
    window: Option<usize>,
}

/// A message, whole, and the version it last changed at.
#[derive(Clone)]
struct Kept {
    header: Header,
    source: Arc<[u8]>,
    version: u64,
}

impl Kept {
    fn change(&mut self, change: &Change<RemoteMailboxId>) {
        let mut mailboxes = std::mem::take(&mut self.header.mailboxes);
        mailboxes.sort_unstable();
        let placement = change.applied_to(&Placement { mailboxes, flags: self.header.flags });
        self.header.mailboxes = placement.mailboxes;
        self.header.flags = placement.flags;
    }
}

impl DemoServer {
    /// A server listing `mailboxes`, with nothing in them yet.
    pub fn new(mailboxes: Vec<RemoteMailbox>) -> Self {
        let server = Server {
            mailboxes,
            messages: HashMap::new(),
            changed: BTreeMap::new(),
            version: 0,
            protected: HashSet::new(),
            held: HashSet::new(),
            address: None,
            failure: None,
            calls: 0,
            outside: 0,
            silent: false,
            batch: BATCH,
            window: None,
        };
        Self { server: Arc::new(Mutex::new(server)), changed: Arc::new(Condvar::new()) }
    }

    /// The same server, giving at most `size` messages a change set (at least one).
    pub fn batches_of(self, size: usize) -> Self {
        lock(&self.server).batch = size.max(1);
        self
    }

    /// The same server, a first read listing only its `newest` messages by when they came (at least
    /// one): the older ones wait to be read back ([`Session::older`]), a batch at a time.
    pub fn window(self, newest: usize) -> Self {
        lock(&self.server).window = Some(newest.max(1));
        self
    }

    /// The same server, its account's address being `address`: mail the account sends itself
    /// arrives in its Inbox.
    pub fn receiving_at(self, address: impl Into<String>) -> Self {
        lock(&self.server).address = Some(address.into());
        self
    }

    /// The same server, never saying what changes on it: each watch of it ends at once.
    pub fn silent(self) -> Self {
        lock(&self.server).silent = true;
        self
    }

    /// A session with it, as an account's worker holds one.
    pub fn session(&self) -> DemoSession {
        DemoSession { server: self.server.clone(), changed: self.changed.clone() }
    }

    /// What sends mail through it, as the worker sending mail holds one.
    pub fn transport(&self) -> DemoTransport {
        DemoTransport { server: self.server.clone() }
    }

    /// A watch of it, which hears of each change made to it elsewhere from now on.
    pub fn watch(&self) -> DemoWatch {
        DemoWatch::new(self.server.clone(), self.changed.clone())
    }

    /// Lists `mailboxes` from now on, as mailboxes made, renamed and deleted elsewhere.
    pub fn list(&self, mailboxes: Vec<RemoteMailbox>) {
        lock(&self.server).mailboxes = mailboxes;
    }

    /// Keeps `header` under its name, in place of any message by that name: mail arriving, or
    /// filed from elsewhere. Its source is empty, for what never reads what a message says;
    /// [`put_whole`](Self::put_whole) gives one.
    pub fn put(&self, header: Header) {
        self.put_whole(header, Vec::new());
    }

    /// [`put`](Self::put), with `source`, the whole message as RFC 5322 source.
    pub fn put_whole(&self, header: Header, source: impl Into<Arc<[u8]>>) {
        let source = source.into();
        self.change_elsewhere(|server| server.put(header, source));
    }

    /// Keeps `header` with no sync ever saying it came, as a server that lost its record of it.
    pub fn put_unsaid(&self, header: Header) {
        // No change it tells of has this version.
        let kept = Kept { source: Arc::default(), version: 0, header };
        lock(&self.server).messages.insert(kept.header.reference.clone(), kept);
    }

    /// Makes `change` to the message it calls `reference`, as another device does.
    pub fn change(&self, reference: &RemoteRef, change: &Change<RemoteMailboxId>) {
        self.change_elsewhere(|server| server.change(reference, change));
    }

    /// Makes `change` to the message it calls `reference` with no sync ever saying so, as a server
    /// that lost its record of it.
    pub fn change_unsaid(&self, reference: &RemoteRef, change: &Change<RemoteMailboxId>) {
        let mut server = lock(&self.server);
        if let Some(kept) = server.messages.get_mut(reference) {
            kept.change(change);
        }
    }

    /// Deletes the message it calls `reference`, as another device does.
    pub fn delete(&self, reference: &RemoteRef) {
        self.change_elsewhere(|server| server.delete(reference));
    }

    /// Won't change or delete the message it calls `reference` when asked to, as a server keeping
    /// a mailbox Ore may only read.
    pub fn protect(&self, reference: RemoteRef) {
        lock(&self.server).protected.insert(reference);
    }

    /// Holds back the source of the message it calls `reference` until what this returns goes: a
    /// session that asks for it waits, as for a long message over a slow connection, unless the
    /// server fails meanwhile. The rest go on.
    pub fn hold(&self, reference: RemoteRef) -> DemoHold {
        lock(&self.server).held.insert(reference.clone());
        DemoHold { server: self.clone(), reference }
    }

    /// Answers every call with `failure` from now on, as a server out of reach or turning Ore away;
    /// none answers as it should again.
    pub fn fail_with(&self, failure: Option<ServerError>) {
        lock(&self.server).failure = failure;
        self.changed.notify_all();
    }

    /// The message it calls `reference`, when it has one.
    pub fn message(&self, reference: &RemoteRef) -> Option<Header> {
        lock(&self.server).messages.get(reference).map(|kept| kept.header.clone())
    }

    /// How many calls it has been asked to do, whether it did them or not.
    pub fn calls(&self) -> usize {
        lock(&self.server).calls
    }

    /// Does `make` to the server as a change made elsewhere: its watches hear of it, when it
    /// changed anything.
    fn change_elsewhere(&self, make: impl FnOnce(&mut Server)) {
        let mut server = lock(&self.server);
        let before = server.version;
        make(&mut server);
        if server.version != before {
            server.outside += 1;
            self.changed.notify_all();
        }
    }
}

impl Server {
    fn put(&mut self, mut header: Header, source: Arc<[u8]>) {
        // A server weighs what it keeps, as IMAP's RFC822.SIZE does.
        if header.size.is_none() && !source.is_empty() {
            header.size = u64::try_from(source.len()).ok();
        }
        let reference = header.reference.clone();
        if let Some(kept) = self.messages.remove(&reference) {
            self.changed.remove(&kept.version);
        }
        self.version += 1;
        self.changed.insert(self.version, reference.clone());
        self.messages.insert(reference, Kept { header, source, version: self.version });
    }

    fn change(&mut self, reference: &RemoteRef, change: &Change<RemoteMailboxId>) {
        let Some(mut kept) = self.messages.get(reference).cloned() else { return };
        kept.change(change);
        self.put(kept.header, kept.source);
    }

    /// Takes `message` to deliver: the copy its sender keeps goes in Sent, Bcc and all, and it
    /// arrives in the Inbox when the account sent it itself.
    fn send(&mut self, message: &Built) -> Result<(), ServerError> {
        let refused = |why: &str| ServerError::Refused(why.to_owned());
        let sent = self.role(MailboxRole::Sent).ok_or_else(|| refused("The server has no Sent mailbox."))?;
        let to_itself = self
            .address
            .as_ref()
            .is_some_and(|address| message.envelope.recipients.iter().any(|recipient| same_email(recipient, address)));
        let inbox = to_itself.then(|| self.role(MailboxRole::Inbox).ok_or_else(|| refused("The server has no Inbox.")));
        let inbox = inbox.transpose()?;
        let received = sent_at(message)?;
        self.file(&message.senders_copy().bytes(), sent, Flags::SEEN, received);
        if let Some(inbox) = inbox {
            self.file(&message.bytes(), inbox, Flags::empty(), received);
        }
        Ok(())
    }

    /// Files the copy its sender keeps of `message`, which went, in `sent`, unless one with its
    /// Message-ID is there: what [`send`](Self::send) files itself.
    fn file_sent(&mut self, message: &Built, sent: &RemoteMailboxId) -> Result<(), ServerError> {
        if !self.lists(sent) {
            return Err(ServerError::Refused(format!("The server has no mailbox “{sent}”.")));
        }
        if self.sent(&message.message_id).is_none() {
            let received = sent_at(message)?;
            self.file(&message.senders_copy().bytes(), sent.clone(), Flags::SEEN, received);
        }
        Ok(())
    }

    /// The copy in Sent of the message with Message-ID `message_id`.
    fn sent(&self, message_id: &str) -> Option<&Header> {
        let sent = self.role(MailboxRole::Sent)?;
        let mut headers = self.messages.values().map(|kept| &kept.header);
        headers.find(|header| header.is_called(message_id) && header.mailboxes.contains(&sent))
    }

    /// Keeps `message` as a draft in `save.mailbox`: the name it keeps it under.
    fn save_draft(&mut self, save: &DraftSave, message: &Built) -> Result<RemoteRef, ServerError> {
        if !self.lists(&save.mailbox) {
            return Err(ServerError::Refused(format!("The server has no mailbox “{}”.", save.mailbox)));
        }
        Ok(self.file(&message.bytes(), save.mailbox.clone(), save.flags, save.stamp.date))
    }

    /// Keeps `source` as a message of its own, filed in `mailbox` and flagged `flags`, which came
    /// at `received`: the name it keeps it under.
    fn file(&mut self, source: &[u8], mailbox: RemoteMailboxId, flags: Flags, received: Timestamp) -> RemoteRef {
        // Named by the version it comes at, it takes a name no message ever had.
        let reference = RemoteRef::new(format!("filed-{}", self.version + 1));
        let listed = listed(source, reference.clone(), received);
        self.put(Header { mailboxes: vec![mailbox], flags, ..listed }, source.into());
        reference
    }

    /// The mailbox it lists with `role`.
    fn role(&self, role: MailboxRole) -> Option<RemoteMailboxId> {
        self.mailboxes.iter().find(|mailbox| mailbox.role == role).map(|mailbox| mailbox.id.clone())
    }

    fn delete(&mut self, reference: &RemoteRef) {
        if let Some(kept) = self.messages.remove(reference) {
            self.changed.remove(&kept.version);
            self.version += 1;
        }
    }

    fn lists(&self, mailbox: &RemoteMailboxId) -> bool {
        self.mailboxes.iter().any(|listed| listed.id == *mailbox)
    }

    /// Does what `call` asks of each message it names, unless it refuses one of them.
    fn perform(&mut self, call: &Call) -> Result<(), ServerError> {
        if let Some(refusal) = self.refusal(call) {
            return Err(refusal);
        }
        for reference in &call.references {
            match &call.work {
                Work::Change(change) => self.change(reference, change),
                Work::DeleteForever | Work::LetGo(_) => self.delete(reference),
            }
        }
        Ok(())
    }

    /// Why it refuses `call`, when it does.
    fn refusal(&self, call: &Call) -> Option<ServerError> {
        if let Work::Change(change) = &call.work
            && let Some(unlisted) = change.mailboxes().find(|mailbox| !self.lists(mailbox))
        {
            return Some(ServerError::Refused(format!("The server has no mailbox “{unlisted}”.")));
        }
        let protected = call.references.iter().any(|reference| self.protected.contains(reference));
        let why = match call.work {
            Work::Change(_) => "The server won’t change that message.",
            Work::DeleteForever | Work::LetGo(_) => "The server won’t delete that message.",
        };
        protected.then(|| ServerError::Refused(why.to_owned()))
    }
}

impl Drop for DemoHold {
    fn drop(&mut self) {
        lock(&self.server.server).held.remove(&self.reference);
        self.server.changed.notify_all();
    }
}

impl DemoSession {
    fn call(&self) -> Result<MutexGuard<'_, Server>, ServerError> {
        call(&self.server)
    }
}

impl Transport for DemoTransport {
    fn find_sent(&mut self, sought: &Sought) -> Result<Option<Receipt>, ServerError> {
        Ok(call(&self.server)?.sent(&sought.message_id).cloned().map(|copy| sought.receipt(copy)))
    }

    fn send(&mut self, message: &Built) -> Result<Option<RemoteRef>, SendError> {
        // It answers at once, or turns the message back: it never leaves one in doubt. As most
        // servers, it doesn't say what it calls the copy it keeps.
        call(&self.server).and_then(|mut server| server.send(message)).map(|()| None).map_err(SendError::TurnedBack)
    }

    fn file_sent(&mut self, message: &Built, sent: &RemoteMailboxId) -> Result<(), ServerError> {
        call(&self.server)?.file_sent(message, sent)
    }
}

impl Session for DemoSession {
    fn mailboxes(&mut self) -> Result<Vec<RemoteMailbox>, ServerError> {
        let server = self.call()?;
        Ok(server.mailboxes.clone())
    }

    fn scopes(&self, _: &[RemoteMailbox]) -> Vec<SyncScope> {
        vec![SyncScope::Account]
    }

    fn sync(&mut self, scope: &SyncScope, state: &SyncState) -> Result<ChangeSet, ServerError> {
        let server = self.call()?;
        whole(scope)?;
        server.sync(state)
    }

    fn older(&mut self, scope: &SyncScope, state: &SyncState) -> Result<ChangeSet, ServerError> {
        let server = self.call()?;
        whole(scope)?;
        server.older(state)
    }

    fn perform(&mut self, call: &Call) -> Answered {
        let done = self.call().and_then(|mut server| server.perform(call));
        Answered::as_one(call, done.map(|()| Vec::new()))
    }

    fn save_draft(&mut self, save: &DraftSave, message: &Built) -> Result<SavedCopy, ServerError> {
        self.call()?.save_draft(save, message).map(SavedCopy::from)
    }

    fn refetch(&mut self, references: &[RemoteRef]) -> Result<Vec<ChangeSet>, ServerError> {
        let server = self.call()?;
        let mut changes = ChangeSet::new(SyncScope::Account);
        for reference in references {
            match server.messages.get(reference) {
                Some(kept) => changes.upserts.push(kept.header.clone()),
                None => changes.vanished.push(reference.clone()),
            }
        }
        Ok(vec![changes])
    }

    fn survey(&mut self, state: &SyncState) -> Result<Option<Survey>, ServerError> {
        self.call()?.survey(state).map(Some)
    }

    fn source(&mut self, reference: &RemoteRef) -> Result<Vec<u8>, ServerError> {
        let server = self.call()?;
        let is_held = |server: &mut Server| server.held.contains(reference) && server.failure.is_none();
        let server = self.changed.wait_while(server, is_held).unwrap_or_else(PoisonError::into_inner);
        if let Some(lost) = &server.failure {
            return Err(lost.clone());
        }
        match server.messages.get(reference) {
            Some(kept) => Ok(kept.source.to_vec()),
            None => Err(ServerError::Refused("The server no longer has that message.".to_owned())),
        }
    }

    fn search(&mut self, search: &ServerSearch, found: &mut dyn FnMut(SearchHits)) -> Result<SearchPage, ServerError> {
        let (hits, page) = self.call()?.search(search)?;
        if !hits.hits.is_empty() {
            found(hits);
        }
        Ok(page)
    }

    fn search_thread(&mut self, thread: &ThreadSearch) -> Result<Vec<ChangeSet>, ServerError> {
        self.call()?.search_thread(thread)
    }
}

/// Refuses to read the server by any `scope` but the whole account.
fn whole(scope: &SyncScope) -> Result<(), ServerError> {
    match scope {
        SyncScope::Account => Ok(()),
        SyncScope::Mailbox(_) => Err(ServerError::Refused("The demo server is read whole.".to_owned())),
    }
}

/// `server`, for one call: counted, and turned back with the failure every call meets while there
/// is one.
fn call(server: &Mutex<Server>) -> Result<MutexGuard<'_, Server>, ServerError> {
    let mut server = lock(server);
    server.calls += 1;
    match &server.failure {
        Some(failure) => Err(failure.clone()),
        None => Ok(server),
    }
}

/// When `message` was sent, as it says.
fn sent_at(message: &Built) -> Result<Timestamp, ServerError> {
    let date = HeaderSummary::of_message(&message.header()).date;
    date.ok_or_else(|| ServerError::Refused("The server takes no message without a date.".to_owned()))
}

/// `source` as the server lists it under `reference`, having come at `received`: with the files its
/// MIME tree says it has, as real servers do. None reads a page for the pictures it shows, nor
/// opens what is packed in a file: Ore learns that as it reads the message whole.
pub fn listed(source: &[u8], reference: RemoteRef, received: Timestamp) -> Header {
    let attachments = listing::attachments(&part::parse(source).outline());
    Header { attachments: attachments.into(), ..ParsedMessage::parse(source).listed(reference, received) }
}

/// The server, even if a thread panicked holding it: each change leaves it whole.
fn lock(server: &Mutex<Server>) -> MutexGuard<'_, Server> {
    server.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
pub(crate) mod tests;
