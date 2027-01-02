//! An IMAP server in memory, for the session's tests: it keeps mailboxes and messages as a server
//! does, and speaks as much IMAP as the session asks of one, over a connection in memory, to the
//! same client a real server's connection gets. What the session sent is kept, to look at. What
//! happens on the server while a connection waits (IDLE) is scripted ([`Idle`]).
//!
//! It can be Gmail's ([`TestServer::gmail`]): every message in All Mail, Trash or Spam, with
//! labels, and each label a folder that shows the messages of All Mail under it. Those folders
//! aren't opened here; what is moved or filed in one goes to All Mail under its label. Or iCloud's
//! ([`TestServer::icloud`]).

mod commands;
mod connection;
pub(crate) mod gmail;
mod icloud;
mod manner;
mod structure;

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use ore_core::{
    AccountId, ChangeSet, Header, RemoteMailboxId, RemoteRef, Secret, ServerError, SyncScope, SyncState, Timestamp,
};
use ore_imap::Client;
use ore_keychain::{Keychain, MemoryKeychain};

use super::dial::sign_in;
use super::{Dial, ImapSession, Way};
use crate::quota::testing::Stopwatch;
use crate::session::known;
use crate::{Credentials, Session};
pub(crate) use connection::Connection;

pub(crate) const USERNAME: &str = "me@example.com";
pub(crate) const PASSWORD: &str = "app-specific password";

/// What a server offers unless a test takes some away.
const CAPABILITIES: [&str; 10] = [
    "IMAP4rev1",
    "LITERAL+",
    "SASL-IR",
    "AUTH=PLAIN",
    "MOVE",
    "UIDPLUS",
    "CONDSTORE",
    "SPECIAL-USE",
    "LIST-EXTENDED",
    "IDLE",
];

/// A server in memory. Each handle is the same server.
#[derive(Clone)]
pub(crate) struct TestServer {
    state: Arc<Mutex<State>>,
    /// Runs as long as connections wait in vain.
    timer: Arc<Stopwatch>,
}

struct State {
    capabilities: Vec<&'static str>,
    /// Who signs in, and with what.
    username: String,
    password: String,
    mailboxes: Vec<Mailbox>,
    /// Every command sent, without its tag, literals and all.
    commands: Vec<String>,
    connections: usize,
    /// How many mailboxes were ever made.
    made: u32,
    /// The connection hangs up on a command, unanswered.
    hang_up: Option<HangUp>,
    /// A command turned down, undone.
    turn_down: Option<TurnDown>,
    /// The mod-sequence of the server's last change.
    modseq: u64,
    /// What happens while connections wait, one each time one starts to.
    idle: VecDeque<Idle>,
    /// Gmail's id for the last message it took in.
    gmail_id: u64,
    /// It refuses a change that names a message its mailbox no longer has.
    refuses_gone: bool,
    /// What it answers anyone who signs in, whatever their password.
    turned_away: Option<&'static str>,
    /// The way to it.
    way: Way,
    arriving: Option<Arriving>,
    /// What the names of the account's own mailboxes start with.
    prefix: &'static str,
    /// It says what it says as another server might ([`manner`]).
    speaks_freely: bool,
    /// How many messages a command is done to at most.
    at_a_time: Option<usize>,
    /// It answers as iCloud does ([`icloud`]).
    is_icloud: bool,
}

/// Mail that arrives as a command is answered.
struct Arriving {
    mailbox: &'static str,
    /// What the command starts with.
    command: &'static str,
    source: String,
    /// How many such commands are answered before it comes.
    after: usize,
}

/// The command a connection hangs up on, unanswered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HangUp {
    /// The next one, which isn't done.
    Next,
    /// The next one that starts so, once it is done.
    After(&'static str),
}

impl HangUp {
    /// Whether the connection hangs up on `command`.
    fn is_on(self, command: &str) -> bool {
        match self {
            Self::Next => true,
            Self::After(name) => command.starts_with(name),
        }
    }
}

/// The next command that starts with `command` is turned down with `said`, its lines as the server
/// says them, the last the command's outcome. A server that says goodbye among them lets go.
struct TurnDown {
    command: &'static str,
    said: &'static [&'static str],
}

/// What happens on the server as a connection starts to wait (IDLE): what a server tells of
/// changes in the mailbox the connection chose, it tells then.
#[derive(Clone)]
pub(crate) enum Idle {
    /// Nothing: the connection waits in vain.
    Quiet,
    /// `source` arrives in `mailbox`.
    Deliver { mailbox: &'static str, source: String },
    /// Message `uid` of `mailbox` is given `flags` elsewhere.
    Flag { mailbox: &'static str, uid: u32, flags: &'static [&'static str] },
    /// Message `uid` of `mailbox` is deleted for good elsewhere.
    Expunge { mailbox: &'static str, uid: u32 },
    /// Message `uid` of Gmail's All Mail is given these labels elsewhere, which Gmail says nothing of.
    Label { uid: u32, labels: &'static [&'static str] },
    /// Message `uid` of `mailbox` is moved to `to` elsewhere.
    Move { mailbox: &'static str, uid: u32, to: &'static str },
    /// The server lets the connection go, saying so.
    Bye,
}

struct Mailbox {
    name: String,
    attributes: Vec<String>,
    /// The label it shows the messages of All Mail under, when it is one of Gmail's label folders.
    view: Option<String>,
    validity: u32,
    next_uid: u32,
    highest_modseq: u64,
    messages: BTreeMap<u32, Message>,
    /// What it shows of them while that is behind what it counts.
    behind: Option<BTreeMap<u32, Message>>,
    /// The messages it no longer has that a search finds still, where its searches trail it.
    still_found: Option<Vec<(u32, Message)>>,
    /// It is listed, and won't be chosen for now.
    broken: bool,
    /// The flags it says it keeps; any while it says none.
    kept_flags: Option<&'static [&'static str]>,
}

#[derive(Clone)]
struct Message {
    flags: Vec<String>,
    modseq: u64,
    date: Timestamp,
    source: Vec<u8>,
    /// Gmail's labels on it, as Gmail writes them, its id for it and for its conversation.
    labels: Vec<String>,
    gmail_id: u64,
    thread: u64,
    trouble: Option<Trouble>,
}

/// What a server makes of a message it has trouble with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Trouble {
    /// Its structure is described so that no client can read it.
    Garbled,
    /// It has no header to give, and a date no client can read.
    Blank,
    /// Any FETCH that names it is refused.
    Refused,
    /// It was given its UID, and no search or FETCH shows it yet.
    Unseen,
}

impl TestServer {
    /// A server with the usual mailboxes, each marked for its use, and nothing in them.
    pub(crate) fn new() -> Self {
        let mailbox = |name: &str, attribute: Option<&str>, validity: u32| {
            Mailbox::new(name, attribute.into_iter().collect(), validity, None)
        };
        Self::with(
            CAPABILITIES.to_vec(),
            vec![
                mailbox("INBOX", None, 101),
                mailbox("Sent", Some("\\Sent"), 102),
                mailbox("Drafts", Some("\\Drafts"), 103),
                mailbox("Archive", Some("\\Archive"), 104),
                mailbox("Junk", Some("\\Junk"), 105),
                mailbox("Trash", Some("\\Trash"), 106),
            ],
        )
    }

    /// A server whose account is new, with its Inbox alone: the names of the others start with
    /// `prefix`, or it won't make them.
    pub(crate) fn bare(prefix: &'static str) -> Self {
        let server = Self::with(CAPABILITIES.to_vec(), vec![Mailbox::new("INBOX", Vec::new(), 101, None)]);
        server.lock().prefix = prefix;
        server.offering("NAMESPACE")
    }

    /// Gmail's server, with its own folders, each marked for its use, and nothing in them: All
    /// Mail, Trash and Spam hold mail, the rest show All Mail's under a label.
    pub(crate) fn gmail() -> Self {
        let held = |name: &str, attribute: &str, validity: u32| Mailbox::new(name, vec![attribute], validity, None);
        let view = |name: &str, attributes: Vec<&str>, label: &str| Mailbox::new(name, attributes, 0, Some(label));
        let mut capabilities = CAPABILITIES.to_vec();
        capabilities.push("X-GM-EXT-1");
        Self::with(
            capabilities,
            vec![
                view("INBOX", vec![], "\\Inbox"),
                Mailbox::new("[Gmail]", vec!["\\Noselect", "\\HasChildren"], 0, None),
                held(gmail::ALL_MAIL, "\\All", gmail::ALL_MAIL_VALIDITY),
                view("[Gmail]/Drafts", vec!["\\Drafts"], "\\Draft"),
                view("[Gmail]/Important", vec!["\\Important"], "\\Important"),
                view("[Gmail]/Sent Mail", vec!["\\Sent"], "\\Sent"),
                held(gmail::SPAM, "\\Junk", gmail::SPAM_VALIDITY),
                view("[Gmail]/Starred", vec!["\\Flagged"], "\\Starred"),
                held(gmail::TRASH, "\\Trash", gmail::TRASH_VALIDITY),
            ],
        )
    }

    fn with(capabilities: Vec<&'static str>, mailboxes: Vec<Mailbox>) -> Self {
        let state = State {
            capabilities,
            username: USERNAME.to_owned(),
            password: PASSWORD.to_owned(),
            made: mailboxes.len() as u32,
            mailboxes,
            commands: Vec::new(),
            connections: 0,
            hang_up: None,
            turn_down: None,
            modseq: 1,
            idle: VecDeque::new(),
            gmail_id: 1_000,
            refuses_gone: false,
            turned_away: None,
            way: Way::default(),
            arriving: None,
            prefix: "",
            speaks_freely: false,
            at_a_time: None,
            is_icloud: false,
        };
        Self { state: Arc::new(Mutex::new(state)), timer: Stopwatch::new() }
    }

    /// The same server, not offering `capability`.
    pub(crate) fn without(self, capability: &str) -> Self {
        self.lock().capabilities.retain(|offered| *offered != capability);
        self
    }

    /// The same server, offering `capability` as well.
    pub(crate) fn offering(self, capability: &'static str) -> Self {
        self.lock().capabilities.push(capability);
        self
    }

    /// The same server, refusing any change that names a message its mailbox no longer has, as one
    /// does that hasn't told the connection yet (RFC 2180).
    pub(crate) fn refusing_the_gone(self) -> Self {
        self.lock().refuses_gone = true;
        self
    }

    /// The same server, saying all it says as another server might ([`manner`]).
    pub(crate) fn speaking_freely(self) -> Self {
        self.lock().speaks_freely = true;
        self
    }

    /// The same server, doing what a command asks to no more than `most` messages, the newest, and
    /// saying how far that went (MESSAGELIMIT, RFC 9738).
    pub(crate) fn taking_at_a_time(self, most: usize) -> Self {
        self.lock().at_a_time = Some(most);
        self
    }

    /// A session with it, signed in with the password the account keeps.
    pub(crate) fn session(&self) -> ImapSession<TestDial> {
        self.session_with(keeping(Some(PASSWORD)))
    }

    /// A session with it, signed in with what `credentials` keep.
    pub(crate) fn session_with(&self, credentials: Credentials) -> ImapSession<TestDial> {
        ImapSession::new(self.dial(credentials))
    }

    /// What reaches it, signing in with what `credentials` keep.
    pub(crate) fn dial(&self, credentials: Credentials) -> TestDial {
        self.dial_as(USERNAME, credentials)
    }

    /// What reaches it, signing in as `username` with what `credentials` keep.
    pub(crate) fn dial_as(&self, username: &str, credentials: Credentials) -> TestDial {
        TestDial { server: self.clone(), username: username.to_owned(), credentials, way: self.way() }
    }

    /// A connection to it, as anyone makes one, on which it greets.
    pub(crate) fn connect(&self) -> Connection {
        self.lock().connections += 1;
        Connection::new(self.state.clone(), self.timer.clone())
    }

    /// What tells how long connections waited in vain.
    pub(crate) fn timer(&self) -> Arc<Stopwatch> {
        self.timer.clone()
    }

    /// The way every session, transport and watch reaches it.
    pub(crate) fn way(&self) -> Way {
        self.lock().way.clone()
    }

    /// Files `source` in `mailbox` flagged `flags`, as mail arriving or filed elsewhere: its UID.
    pub(crate) fn deliver(&self, mailbox: &str, source: &str, flags: &[&str]) -> u32 {
        self.lock().deliver(mailbox, source, flags)
    }

    /// Files `source` in `mailbox`, having come at `date`: its UID.
    pub(crate) fn deliver_at(&self, mailbox: &str, source: &str, date: Timestamp) -> u32 {
        self.lock().file(mailbox, Vec::new(), Some(date), source.as_bytes().to_vec())
    }

    /// Makes `mailbox` list as well, marked with `attributes`.
    pub(crate) fn add_mailbox(&self, name: &str, attributes: &[&str]) {
        self.lock().add_mailbox(name, attributes);
    }

    /// Gives message `uid` of `mailbox` these flags, as another device does.
    pub(crate) fn set_flags(&self, mailbox: &str, uid: u32, flags: &[&str]) {
        self.lock().set_flags(mailbox, uid, flags);
    }

    /// Deletes message `uid` of `mailbox` for good, as another device does.
    pub(crate) fn expunge(&self, mailbox: &str, uid: u32) {
        self.lock().expunge(mailbox, uid);
    }

    /// Deletes message `uid` of `mailbox` for good without counting the change (HIGHESTMODSEQ), as a
    /// server that numbers changes of flags alone does.
    pub(crate) fn expunge_uncounted(&self, mailbox: &str, uid: u32) {
        self.lock().mailbox_mut(mailbox).expect("a mailbox the server has").remove(uid);
    }

    /// Has `mailbox` refuse to be chosen from now on, listed still, as one the server fails to
    /// read.
    pub(crate) fn break_mailbox(&self, mailbox: &str) {
        self.lock().mailbox_mut(mailbox).unwrap().broken = true;
    }

    /// Has `mailbox`, which refused to be chosen, be chosen again.
    pub(crate) fn mend_mailbox(&self, mailbox: &str) {
        self.lock().mailbox_mut(mailbox).unwrap().broken = false;
    }

    /// Has `mailbox` show what it holds now, whatever happens to it, while the numbers it says of
    /// itself (UIDNEXT, HIGHESTMODSEQ) go on, as Gmail's may for a moment: until it
    /// [catches up](Self::catch_up).
    pub(crate) fn fall_behind(&self, mailbox: &str) {
        let mut state = self.lock();
        let mailbox = state.mailbox_mut(mailbox).unwrap();
        mailbox.behind = Some(mailbox.messages.clone());
    }

    /// Has `mailbox` show all it holds again.
    pub(crate) fn catch_up(&self, mailbox: &str) {
        self.lock().mailbox_mut(mailbox).unwrap().behind = None;
    }

    /// Describes the structure of message `uid` of `mailbox` so that no client can read it.
    pub(crate) fn garble_structure(&self, mailbox: &str, uid: u32) {
        self.trouble(mailbox, uid, Some(Trouble::Garbled));
    }

    /// Has the server have `trouble` with message `uid` of `mailbox` from now on, or none.
    pub(crate) fn trouble(&self, mailbox: &str, uid: u32, trouble: Option<Trouble>) {
        self.lock().message_mut(mailbox, uid).trouble = trouble;
    }

    /// Has `mailbox` count its changes from `modseq` on, as one put back from a backup does.
    pub(crate) fn count_from(&self, mailbox: &str, modseq: u64) {
        let mut state = self.lock();
        state.modseq = modseq;
        let mailbox = state.mailbox_mut(mailbox).expect("a mailbox the server has");
        mailbox.highest_modseq = modseq;
        mailbox.messages.values_mut().for_each(|message| message.modseq = modseq);
    }

    /// Has `mailbox` say which flags it keeps, and keep no other.
    pub(crate) fn keep_flags(&self, mailbox: &str, flags: &'static [&'static str]) {
        self.lock().mailbox_mut(mailbox).expect("a mailbox the server has").kept_flags = Some(flags);
    }

    /// Has `source` arrive in the Inbox just as the server answers the second command from now that
    /// starts with `command`, told of with that answer.
    pub(crate) fn arriving_at(&self, command: &'static str, source: String) {
        self.lock().arriving = Some(Arriving { mailbox: "INBOX", command, source, after: 1 });
    }

    /// Has the server file `source` in Sent itself, as one that keeps what it sends does, just as it takes
    /// what is filed next.
    pub(crate) fn filing_its_own(&self, source: String) {
        self.lock().arriving = Some(Arriving { mailbox: "Sent", command: "APPEND", source, after: 0 });
    }

    /// What happens while connections wait: one of `events` each time one starts to, in turn.
    /// Once none is left, the next connection to wait is hung up on.
    pub(crate) fn while_idle(&self, events: impl IntoIterator<Item = Idle>) {
        self.lock().idle.extend(events);
    }

    /// Numbers `mailbox`'s messages afresh under a new UIDVALIDITY, as a server rebuilt does.
    pub(crate) fn renumber(&self, mailbox: &str) {
        let mut state = self.lock();
        let mailbox = state.mailbox_mut(mailbox).expect("a mailbox the server has");
        let messages: Vec<Message> = std::mem::take(&mut mailbox.messages).into_values().collect();
        mailbox.still_found.iter_mut().for_each(Vec::clear);
        mailbox.validity += 1_000;
        mailbox.next_uid = 1;
        for message in messages {
            mailbox.add(message);
        }
    }

    /// The UIDs `mailbox` holds, ascending.
    pub(crate) fn uids(&self, mailbox: &str) -> Vec<u32> {
        self.lock().mailbox(mailbox).map(|mailbox| mailbox.messages.keys().copied().collect()).unwrap_or_default()
    }

    /// The flags of message `uid` of `mailbox`.
    pub(crate) fn flags(&self, mailbox: &str, uid: u32) -> Vec<String> {
        let state = self.lock();
        let message = state.mailbox(mailbox).and_then(|mailbox| mailbox.messages.get(&uid));
        message.map(|message| message.flags.clone()).unwrap_or_default()
    }

    /// What message `uid` of `mailbox` says, whole.
    pub(crate) fn source(&self, mailbox: &str, uid: u32) -> Option<String> {
        let state = self.lock();
        let message = state.mailbox(mailbox)?.messages.get(&uid)?;
        Some(String::from_utf8_lossy(&message.source).into_owned())
    }

    /// `mailbox`'s UIDVALIDITY.
    pub(crate) fn validity(&self, mailbox: &str) -> u32 {
        self.lock().mailbox(mailbox).map_or(0, |mailbox| mailbox.validity)
    }

    /// Every command sent since the last time they were taken, without tags.
    pub(crate) fn take_commands(&self) -> Vec<String> {
        std::mem::take(&mut self.lock().commands)
    }

    /// How many connections were made to it.
    pub(crate) fn connections(&self) -> usize {
        self.lock().connections
    }

    /// Hangs up on the next command, as a server that dropped an idle connection does.
    pub(crate) fn hang_up(&self) {
        self.lock().hang_up = Some(HangUp::Next);
    }

    /// Hangs up once it has done the next command that starts with `command`, its answer unsaid: as
    /// a connection lost on the way back leaves a client not knowing what was done.
    pub(crate) fn hang_up_after(&self, command: &'static str) {
        self.lock().hang_up = Some(HangUp::After(command));
    }

    /// Turns down the next command that starts with `command`, undone, saying `said`: its last line
    /// the command's outcome (`NO …`), any before it said on the way (`* BYE …`).
    pub(crate) fn turn_down(&self, command: &'static str, said: &'static [&'static str]) {
        self.lock().turn_down = Some(TurnDown { command, said });
    }

    /// Takes `password` from now on.
    pub(crate) fn change_password(&self, password: &str) {
        self.lock().password = password.to_owned();
    }

    /// Answers anyone who signs in with `answer` from now on (`NO Too many connections`).
    pub(crate) fn turn_sign_ins_away(&self, answer: &'static str) {
        self.lock().turned_away = Some(answer);
    }

    /// Signs in no one but `username` from now on.
    pub(crate) fn take_username(&self, username: &str) {
        self.lock().username = username.to_owned();
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl State {
    /// Makes a mailbox, numbered as none before it was, one of the same name among them.
    fn add_mailbox(&mut self, name: &str, attributes: &[&str]) {
        let mailbox = Mailbox::new(name, attributes.to_vec(), 200 + self.made, None);
        self.mailboxes.push(Mailbox { still_found: self.is_icloud.then(Vec::new), ..mailbox });
        self.made += 1;
    }

    fn next_modseq(&mut self) -> u64 {
        self.modseq += 1;
        self.modseq
    }

    fn deliver(&mut self, mailbox: &str, source: &str, flags: &[&str]) -> u32 {
        let flags = flags.iter().map(|flag| (*flag).to_owned()).collect();
        self.file(mailbox, flags, None, source.as_bytes().to_vec())
    }

    /// Files a message of `source` flagged `flags` in `mailbox`, dated `date` or by its UID, as
    /// a new message of its own: its UID.
    fn file(&mut self, mailbox: &str, flags: Vec<String>, date: Option<Timestamp>, source: Vec<u8>) -> u32 {
        let modseq = self.next_modseq();
        self.gmail_id += 1;
        let gmail_id = self.gmail_id;
        let mailbox = self.mailbox_mut(mailbox).expect("a mailbox the server has");
        let date = date
            .unwrap_or_else(|| Timestamp::from_second(1_790_000_000 + i64::from(mailbox.next_uid)).expect("a date"));
        let message =
            Message { flags, modseq, date, source, labels: Vec::new(), gmail_id, thread: gmail_id, trouble: None };
        mailbox.add(message)
    }

    /// Whether mail arrives in the Inbox as `command` is answered. What arrives is there from now on.
    fn arrives_at(&mut self, command: &str) -> bool {
        let Some(arriving) = self.arriving.as_mut().filter(|arriving| command.starts_with(arriving.command)) else {
            return false;
        };
        if arriving.after > 0 {
            arriving.after -= 1;
            return false;
        }
        let Some(Arriving { mailbox, source, .. }) = self.arriving.take() else { return false };
        self.deliver(mailbox, &source, &[]);
        mailbox == "INBOX"
    }

    fn set_flags(&mut self, mailbox: &str, uid: u32, flags: &[&str]) {
        let modseq = self.next_modseq();
        let mailbox = self.mailbox_mut(mailbox).expect("a mailbox the server has");
        let message = mailbox.messages.get_mut(&uid).expect("a message the mailbox has");
        message.flags = flags.iter().map(|flag| (*flag).to_owned()).collect();
        message.modseq = modseq;
        mailbox.highest_modseq = modseq;
    }

    fn expunge(&mut self, mailbox: &str, uid: u32) {
        let modseq = self.next_modseq();
        let mailbox = self.mailbox_mut(mailbox).expect("a mailbox the server has");
        mailbox.remove(uid);
        mailbox.highest_modseq = modseq;
    }

    /// Moves message `uid` of `mailbox` to `to`.
    fn move_message(&mut self, mailbox: &str, uid: u32, to: &str) {
        let message = self.message_mut(mailbox, uid).clone();
        self.expunge(mailbox, uid);
        let modseq = self.next_modseq();
        self.mailbox_mut(to).expect("a mailbox the server has").add(Message { modseq, ..message });
    }

    fn message_mut(&mut self, mailbox: &str, uid: u32) -> &mut Message {
        let mailbox = self.mailbox_mut(mailbox).expect("a mailbox the server has");
        mailbox.messages.get_mut(&uid).expect("a message the mailbox has")
    }

    fn offers(&self, capability: &str) -> bool {
        self.capabilities.iter().any(|offered| offered.eq_ignore_ascii_case(capability))
    }

    fn mailbox(&self, name: &str) -> Option<&Mailbox> {
        self.mailboxes.iter().find(|mailbox| mailbox.is(name))
    }

    fn mailbox_mut(&mut self, name: &str) -> Option<&mut Mailbox> {
        self.mailboxes.iter_mut().find(|mailbox| mailbox.is(name))
    }
}

impl Mailbox {
    fn new(name: &str, attributes: Vec<&str>, validity: u32, view: Option<&str>) -> Self {
        Self {
            name: name.to_owned(),
            attributes: attributes.into_iter().map(str::to_owned).collect(),
            view: view.map(str::to_owned),
            validity,
            next_uid: 1,
            highest_modseq: 1,
            messages: BTreeMap::new(),
            behind: None,
            still_found: None,
            broken: false,
            kept_flags: None,
        }
    }

    fn is(&self, name: &str) -> bool {
        self.name == name || (self.name == "INBOX" && name.eq_ignore_ascii_case("INBOX"))
    }

    /// The messages it shows whoever looks.
    fn shown(&self) -> &BTreeMap<u32, Message> {
        self.behind.as_ref().unwrap_or(&self.messages)
    }

    /// The message number of message `uid`: where it stands among the messages, counting from 1.
    fn number(&self, uid: u32) -> Option<usize> {
        self.messages.keys().position(|&held| held == uid).map(|index| index + 1)
    }

    /// Has message `uid` gone.
    fn remove(&mut self, uid: u32) {
        let Some(mut message) = self.messages.remove(&uid) else { return };
        if let Some(still_found) = &mut self.still_found {
            message.flags.retain(|flag| !flag.eq_ignore_ascii_case("\\Deleted"));
            still_found.push((uid, message));
        }
    }

    /// Files `message` under the next UID: the UID.
    fn add(&mut self, message: Message) -> u32 {
        let uid = self.next_uid;
        self.next_uid += 1;
        self.highest_modseq = self.highest_modseq.max(message.modseq);
        self.messages.insert(uid, message);
        uid
    }
}

/// How a test session reaches a [`TestServer`]: a connection in memory, signed in as a real one
/// is.
pub(crate) struct TestDial {
    server: TestServer,
    username: String,
    credentials: Credentials,
    way: Way,
}

impl Dial for TestDial {
    type Connection = Connection;

    fn dial(&mut self) -> Result<Client<Connection>, ServerError> {
        let password = self.credentials.password()?;
        let client = Client::greet(self.server.connect()).map_err(super::failure::failure)?;
        sign_in(client, &self.username, &password)
    }

    fn way(&self) -> &Way {
        &self.way
    }
}

/// The credentials of an account whose password, kept in a keychain in memory, is `password`;
/// none kept for `None`.
pub(crate) fn keeping(password: Option<&str>) -> Credentials {
    let keychain = MemoryKeychain::new();
    let account = AccountId(1);
    if let Some(password) = password {
        keychain.write(account, &Secret::new(password)).expect("a keychain in memory keeps it");
    }
    Credentials::new(Arc::new(keychain), account)
}

/// The `n`th note from Ploy, as sent: plain text, with a Message-ID of its own.
pub(crate) fn note(n: u32) -> String {
    format!(
        "From: Ploy <ploy@example.com>\r\nTo: Me <me@example.com>\r\nSubject: Note {n}\r\n\
         Date: Tue, 1 Jan 2030 09:00:00 +0000\r\nMessage-ID: <note-{n}@example.com>\r\n\
         Content-Type: text/plain; charset=utf-8\r\n\r\nWhat note {n} says.\r\n"
    )
}

/// The mailbox the server calls `name`.
pub(crate) fn mailbox(name: &str) -> RemoteMailboxId {
    RemoteMailboxId::new(name)
}

/// The scope that reads the mailbox the server calls `name`.
pub(crate) fn scope(name: &str) -> SyncScope {
    SyncScope::Mailbox(mailbox(name))
}

/// The name of message `uid` of `mailbox`, numbered under `validity`.
pub(crate) fn named(mailbox: &str, validity: u32, uid: u32) -> RemoteRef {
    RemoteRef::new(format!("{mailbox}:{validity}:{uid}"))
}

/// What Ore keeps of one scope between syncs, as the store does: how far it was read, and each
/// message it holds, by name.
#[derive(Default)]
pub(crate) struct Held {
    pub(crate) state: SyncState,
    pub(crate) messages: BTreeMap<RemoteRef, Header>,
}

impl Held {
    /// One sync of `scope`, taken in: what it said.
    pub(crate) fn sync(&mut self, session: &mut impl Session, scope: &SyncScope) -> ChangeSet {
        let changes = session.sync(scope, &self.state).expect("the server answers");
        self.take(&changes);
        changes
    }

    /// One read back of `scope` for older mail, taken in: what it said.
    pub(crate) fn older(&mut self, session: &mut impl Session, scope: &SyncScope) -> ChangeSet {
        let changes = session.older(scope, &self.state).expect("the server answers");
        self.take(&changes);
        changes
    }

    /// Syncs `scope` until a pass ends: each change set it took.
    pub(crate) fn sync_through(&mut self, session: &mut impl Session, scope: &SyncScope) -> Vec<ChangeSet> {
        let mut taken = Vec::new();
        loop {
            let changes = self.sync(session, scope);
            let more = changes.more();
            taken.push(changes);
            if !more {
                return taken;
            }
        }
    }

    /// The subjects of the messages held, newest first.
    pub(crate) fn subjects(&self) -> Vec<String> {
        let mut headers: Vec<&Header> = self.messages.values().collect();
        headers.sort_by_key(|header| std::cmp::Reverse(header.received));
        headers.into_iter().map(|header| header.subject.clone()).collect()
    }

    pub(crate) fn take(&mut self, changes: &ChangeSet) {
        if changes.reset {
            *self = Self::default();
        }
        for header in &changes.upserts {
            self.messages.insert(header.reference.clone(), header.clone());
        }
        for (reference, flags) in &changes.flags {
            if let Some(header) = self.messages.get_mut(reference) {
                header.flags = *flags;
            }
        }
        for (reference, mailboxes) in &changes.placements {
            if let Some(header) = self.messages.get_mut(reference) {
                header.mailboxes.clone_from(mailboxes);
            }
        }
        for reference in &changes.vanished {
            self.messages.remove(reference);
        }
        if let Some(cursor) = &changes.cursor {
            self.state.progress.cursor = Some(cursor.clone());
        }
        self.state.progress.reached_end |= changes.reached_end;
        self.state.known = known(self.messages.keys().cloned());
    }
}
