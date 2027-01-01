//! (Tests only.) Outlook in memory, behind [`Http`]: what Graph sessions, transports and watches
//! are tried against, with Microsoft's token server beside it. It keeps folders, messages (each its
//! source, folder, flags, the files added to it and when it came), the changes delta rounds are
//! read from, upload sessions and what it sent ([`sending`]), and answers Graph's requests, and
//! batches of them, as Graph does, as far as Ore asks ([`routes`]), or as it fails to ([`Failure`]). It
//! takes no request that Microsoft doesn't document ([`documented`]).
//! What tests do to it stands for mail arriving and other devices.
//!
//! It is as unhelpful as Graph is known to be: `wiki/sync/outlook.md` says what of that is
//! Microsoft's word, and what was seen.

mod describing;
pub(crate) mod documented;
mod failing;
mod finding;
pub(crate) mod in_step;
mod listing;
mod routes;
mod sending;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard};

use jiff::SignedDuration;
use ore_core::{Address, OutgoingMessage, Secret, ServerError, Stamp, Timestamp};
use ore_mime::builder::{self, Built, Purpose};
use ore_mime::message::HeaderSummary;
use ore_net::{FetchError, Http, Request, Response};
use ore_oauth::{AccessTokens, Clock, Grant, Keep};

pub(crate) use failing::Failure;
pub(crate) use listing::ordinary;
pub(crate) use sending::{Copy, Pace};

use super::{GraphAccount, client};
use crate::quota::testing::Stopwatch;

/// Where upload sessions take files: a host of their own, as Outlook's are.
pub(crate) const UPLOADS: &str = "https://uploads.outlook.test/sessions/";

/// The folders Graph names, as every mailbox has them: each well-known name, the folder's name,
/// and the well-known name of the folder it sits in.
const WELL_KNOWN: [(&str, &str, Option<&str>); 10] = [
    ("msgfolderroot", "Top of Information Store", None),
    ("inbox", "Inbox", Some("msgfolderroot")),
    ("sentitems", "Sent Items", Some("msgfolderroot")),
    ("drafts", "Drafts", Some("msgfolderroot")),
    ("deleteditems", "Deleted Items", Some("msgfolderroot")),
    ("junkemail", "Junk Email", Some("msgfolderroot")),
    ("archive", "Archive", Some("msgfolderroot")),
    ("outbox", "Outbox", Some("msgfolderroot")),
    ("syncissues", "Sync Issues", Some("msgfolderroot")),
    (DUMPSTER, "Deletions", None),
];

/// Where Outlook keeps a message deleted from Deleted Items for a while: no listing names it, and the
/// message still answers to its id.
const DUMPSTER: &str = "recoverableitemsdeletions";

/// Outlook in memory. Clones of the handle are the same Outlook.
pub(crate) struct Graph {
    state: Mutex<State>,
}

struct State {
    folders: Vec<Folder>,
    messages: BTreeMap<String, Kept>,
    /// Every change to a message, in order: what delta rounds read.
    changes: Vec<Change>,
    /// The number of the last change.
    seq: u64,
    /// When it is: each change takes a second.
    clock: Timestamp,
    /// Delta rounds that started before this change are forgotten.
    forgotten: u64,
    /// The number the next message, folder or upload session is named by.
    next: u64,
    uploads: BTreeMap<String, Upload>,
    sent: Vec<Sent>,
    /// The messages whose senders were told that they were read.
    receipts: Vec<String>,
    sending: sending::Sending,
    /// Every request to Graph itself, batches whole, and to upload sessions.
    asked: Vec<Request>,
    /// What requests meet instead of their answers, the first that is for one.
    failures: Vec<Failure>,
    /// How many entries a page of a delta round holds at most, however many were asked for: as many, for
    /// none.
    delta_page: Option<usize>,
    /// Lists come in pages as short as Graph may make them, and rounds say again what they said.
    is_sparing: bool,
    /// How many requests of a batch Graph runs, turning the rest away as too many at once: all, for
    /// none.
    at_once: Option<usize>,
    /// The most messages a search finds.
    finds: usize,
    /// MAPI properties, and whether a receipt is asked for, can be set on drafts only.
    only_drafts_properties: bool,
    /// What Exchange drops of a draft as it is made.
    drops: Vec<Dropped>,
    /// How many access tokens the token server has handed out.
    trades: u32,
}

/// A folder as Graph keeps it.
struct Folder {
    id: String,
    name: String,
    parent: Option<String>,
    well_known: Option<&'static str>,
    /// No listing names it.
    hidden: bool,
    /// It is a search folder: it lists what a search finds, and holds nothing.
    searches: bool,
}

/// A header of a draft made from MIME that Exchange may not keep: Microsoft doesn't say of either.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Dropped {
    /// `X-Ore-Draft-ID`, as one it keeps of mail that was delivered alone.
    DraftId,
    /// Its Message-ID, for one of its own.
    MessageId,
}

/// A message as Graph keeps it.
struct Kept {
    folder: String,
    source: Vec<u8>,
    received: Timestamp,
    /// When it was sent, where that wasn't as it came.
    sent: Option<Timestamp>,
    read: bool,
    flagged: bool,
    draft: bool,
    /// It says that it was handed in to be sent.
    submitted: bool,
    /// What was last done with it (PidTagLastVerbExecuted): 102 answered, 104 forwarded.
    verb: Option<i64>,
    /// The icon it is shown by (PidTagIconIndex): 261 answered, 262 forwarded.
    icon: Option<i64>,
    /// Whoever sent it is to hear once it is read.
    asks_for_receipt: bool,
    /// Outlook kept the `X-Ore-Draft-ID` it was made with.
    names_draft: bool,
    /// The files added to it after it was made.
    files: Vec<File>,
}

impl Kept {
    /// Whether `source` asks for a receipt once it is read (RFC 8098).
    fn asks_for_receipt(source: &[u8]) -> bool {
        String::from_utf8_lossy(source).contains("\r\nDisposition-Notification-To:")
    }

    fn sent(&self) -> Timestamp {
        self.sent.unwrap_or(self.received)
    }

    /// How many bytes it is kept in, with the files added to it.
    fn size(&self) -> usize {
        self.source.len() + self.files.iter().map(|file| file.data.len()).sum::<usize>()
    }
}

/// A file added to a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct File {
    pub name: String,
    pub content_type: String,
    /// The Content-ID its message's HTML shows it by, when it is inline.
    pub shown_as: Option<String>,
    pub data: Vec<u8>,
}

/// One change to message `id`.
struct Change {
    seq: u64,
    at: Timestamp,
    id: String,
    what: What,
}

/// What changed of a message.
enum What {
    /// It came to `folder`.
    Came { folder: String },
    /// It left `from`, for `to` where it went on being kept.
    Left { from: String, to: Option<String> },
    /// These of its fields changed, in `folder`.
    Fields { folder: String, fields: BTreeSet<&'static str> },
}

/// An upload session: a file of `size` bytes, so far those `file` holds, on its way to message
/// `message`.
struct Upload {
    message: String,
    file: File,
    size: usize,
}

/// A message Graph sent, as RFC 5322 source, with the files added to it before it went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Sent {
    pub source: Vec<u8>,
    pub files: Vec<File>,
}

impl Graph {
    /// Outlook for an account with nothing in it yet but the folders every mailbox has, each
    /// folder Graph names called `f-` and its well-known name (`f-inbox`).
    pub fn new() -> Arc<Self> {
        let folders = WELL_KNOWN
            .iter()
            .map(|(name, display, parent)| Folder {
                id: format!("f-{name}"),
                name: (*display).to_owned(),
                parent: parent.map(|parent| format!("f-{parent}")),
                well_known: Some(*name),
                hidden: *name == DUMPSTER,
                searches: false,
            })
            .collect();
        let state = State {
            folders,
            messages: BTreeMap::new(),
            changes: Vec::new(),
            seq: 100,
            clock: at(1_796_000_000),
            forgotten: 0,
            next: 1,
            uploads: BTreeMap::new(),
            sent: Vec::new(),
            receipts: Vec::new(),
            sending: sending::Sending::default(),
            asked: Vec::new(),
            failures: Vec::new(),
            delta_page: None,
            is_sparing: false,
            at_once: None,
            finds: listing::MOST_FOUND,
            only_drafts_properties: false,
            drops: Vec::new(),
            trades: 0,
        };
        Arc::new(Self { state: Mutex::new(state) })
    }

    /// A folder of the person's, `id`, named `name`, in folder `parent`.
    pub fn folder(&self, id: &str, name: &str, parent: &str) {
        self.lock().make_folder(id, name, parent, false);
    }

    /// A search folder, `id`, named `name`, in folder `parent`.
    pub fn search_folder(&self, id: &str, name: &str, parent: &str) {
        self.lock().make_folder(id, name, parent, true);
    }

    /// Moves folder `id` into folder `parent`, as another device does: deleting one moves it to
    /// Deleted Items.
    pub fn move_folder(&self, id: &str, parent: &str) {
        let mut state = self.lock();
        let folder = state.folders.iter_mut().find(|folder| folder.id == id).unwrap();
        folder.parent = Some(parent.to_owned());
    }

    /// Deletes folder `id` for good, and the mail in it, as another device does.
    pub fn remove_folder(&self, id: &str) {
        let mut state = self.lock();
        let held: Vec<String> =
            state.messages.iter().filter(|(_, kept)| kept.folder == id).map(|(message, _)| message.clone()).collect();
        for message in &held {
            state.purge(message);
        }
        state.folders.retain(|folder| folder.id != id);
    }

    /// The id of the account's Archive: the one Graph names, or the folder at the top called so.
    pub fn archive(&self) -> Option<String> {
        let state = self.lock();
        let is_archive = |folder: &&Folder| {
            let is_called_so = folder.name == "Archive" && folder.parent.as_deref() == Some("f-msgfolderroot");
            folder.well_known == Some("archive") || is_called_so
        };
        state.folders.iter().find(is_archive).map(|folder| folder.id.clone())
    }

    /// Takes `source` in at `received`, unread, into `folder`, as mail arriving: its id.
    pub fn put(&self, source: &[u8], folder: &str, received: Timestamp) -> String {
        let kept = Kept {
            folder: folder.to_owned(),
            source: source.to_vec(),
            received,
            sent: None,
            read: false,
            flagged: false,
            draft: false,
            submitted: false,
            verb: None,
            icon: None,
            asks_for_receipt: Kept::asks_for_receipt(source),
            names_draft: true,
            files: Vec::new(),
        };
        self.lock().add(kept)
    }

    /// Has message `id` have been sent at `sent`, however long it took to come.
    pub fn date(&self, id: &str, sent: Timestamp) {
        self.lock().messages.get_mut(id).unwrap().sent = Some(sent);
    }

    /// Finds at most `finds` messages in a search from now on.
    pub fn find_at_most(&self, finds: usize) {
        self.lock().finds = finds;
    }

    /// Marks message `id` read or unread, as another device does.
    pub fn set_read(&self, id: &str, read: bool) {
        self.lock().change(id, &["isRead"], |kept| kept.read = read);
    }

    /// Flags message `id` for follow-up or clears it, as another device does.
    pub fn set_flagged(&self, id: &str, flagged: bool) {
        self.lock().change(id, &["flag"], |kept| kept.flagged = flagged);
    }

    /// Makes message `id` a draft, as one the account is writing.
    pub fn set_draft(&self, id: &str) {
        self.lock().change(id, &["isDraft"], |kept| kept.draft = true);
    }

    /// Has draft `id` say `source` instead, as another device writing on in it does: it keeps its id.
    pub fn rewrite(&self, id: &str, source: &[u8]) {
        self.lock().change(id, &["subject", "bodyPreview", "toRecipients"], |kept| kept.source = source.to_vec());
    }

    /// Has message `id` be another version, nothing of it changed, as something Exchange does of its own
    /// accord may.
    pub fn touch(&self, id: &str) {
        self.lock().change(id, &["changeKey"], |_| {});
    }

    /// Notes that message `id` was answered (102) or forwarded (104), as another device does.
    pub fn set_verb(&self, id: &str, verb: i64) {
        self.lock().change(id, &["singleValueExtendedProperties"], |kept| kept.verb = Some(verb));
    }

    /// Sends draft `id`, as another device does: it keeps its id, in Sent Items.
    pub fn send_elsewhere(&self, id: &str) {
        let mut state = self.lock();
        state.file(id, "f-sentitems");
        state.change(id, &["isDraft"], |kept| kept.draft = false);
    }

    /// Moves message `id` to `folder`, as another device does: it keeps its id.
    pub fn move_to(&self, id: &str, folder: &str) {
        self.lock().file(id, folder);
    }

    /// Deletes message `id` as another device does, from Deleted Items too: it is in no folder any
    /// listing names, though its id still says where it is for a while.
    pub fn delete(&self, id: &str) {
        self.lock().file(id, &format!("f-{DUMPSTER}"));
    }

    /// Deletes message `id` for good, as when the time Outlook keeps it for runs out.
    pub fn purge(&self, id: &str) {
        self.lock().purge(id);
    }

    /// Has it be `now`, unless it is later already.
    pub fn turn_to(&self, now: Timestamp) {
        let mut state = self.lock();
        state.clock = state.clock.max(now);
    }

    /// Forgets the delta rounds so far, as Graph does after a while: one that started before now
    /// is answered 410.
    pub fn forget_rounds(&self) {
        let mut state = self.lock();
        state.seq += 1;
        state.forgotten = state.seq;
    }

    /// Has no delta round name what `change` does to it, as Graph is known to leave out now and then.
    pub fn unsaid(&self, change: impl FnOnce(&Self)) {
        let said = self.lock().seq;
        change(self);
        self.lock().changes.retain(|change| change.seq <= said);
    }

    /// Has a page of a delta round hold `entries` at most from now on.
    pub fn page_rounds_by(&self, entries: usize) {
        self.lock().delta_page = Some(entries);
    }

    /// Has lists and rounds be as unhelpful from now on as Microsoft says to expect: a page holds fewer than
    /// asked for, or none, though more follow (<https://learn.microsoft.com/en-us/graph/paging>), and a
    /// message changed twice is named twice, and again in the next round
    /// (<https://learn.microsoft.com/en-us/graph/delta-query-overview#replays>).
    pub fn answer_sparingly(&self) {
        self.lock().is_sparing = true;
    }

    pub fn folder_of(&self, id: &str) -> Option<String> {
        self.lock().messages.get(id).map(|kept| kept.folder.clone())
    }

    /// Whether message `id` is read and flagged.
    pub fn flags_of(&self, id: &str) -> Option<(bool, bool)> {
        self.lock().messages.get(id).map(|kept| (kept.read, kept.flagged))
    }

    /// What was last done with message `id`: 102 answered, 104 forwarded.
    pub fn verb_of(&self, id: &str) -> Option<i64> {
        self.lock().messages.get(id).and_then(|kept| kept.verb)
    }

    /// The messages whose senders Outlook told that they were read, in order.
    pub fn receipts(&self) -> Vec<String> {
        self.lock().receipts.clone()
    }

    /// The icon message `id` is shown by: 261 answered, 262 forwarded.
    pub fn icon_of(&self, id: &str) -> Option<i64> {
        self.lock().messages.get(id).and_then(|kept| kept.icon)
    }

    /// Has MAPI properties be set on drafts only, as one of Microsoft's pages has it and another
    /// doesn't; and so with whether a receipt is asked for, which they say nothing of.
    pub fn keep_properties_of_drafts_only(&self) {
        self.lock().only_drafts_properties = true;
    }

    /// Has every draft made from now on lose what `dropped` names.
    pub fn drop_of_drafts(&self, dropped: &[Dropped]) {
        self.lock().drops = dropped.to_vec();
    }

    pub fn source_of(&self, id: &str) -> Option<Vec<u8>> {
        self.lock().messages.get(id).map(|kept| kept.source.clone())
    }

    pub fn files_of(&self, id: &str) -> Option<Vec<File>> {
        self.lock().messages.get(id).map(|kept| kept.files.clone())
    }

    /// The id of every message there is, by when they were made.
    pub fn ids(&self) -> Vec<String> {
        let state = self.lock();
        let made = |id: &String| id.trim_start_matches('m').parse::<u64>().unwrap();
        let mut ids: Vec<String> = state.messages.keys().cloned().collect();
        ids.sort_by_key(made);
        ids
    }

    /// The ids of the messages in `folder`, by when they came.
    pub fn ids_in(&self, folder: &str) -> Vec<String> {
        let state = self.lock();
        let mut ids: Vec<(&Timestamp, &String)> = state
            .messages
            .iter()
            .filter(|(_, kept)| kept.folder == folder)
            .map(|(id, kept)| (&kept.received, id))
            .collect();
        ids.sort();
        ids.into_iter().map(|(_, id)| id.clone()).collect()
    }

    /// What Graph sent, in the order it went.
    pub fn sent(&self) -> Vec<Sent> {
        self.lock().sent.clone()
    }

    /// Every request so far, batches whole.
    pub fn asked(&self) -> Vec<Request> {
        self.lock().asked.clone()
    }

    /// The path of every request so far, those in batches each on its own, with its method.
    pub fn asked_for(&self) -> Vec<String> {
        self.asked().iter().flat_map(routes::paths).collect()
    }

    /// Runs only `at_once` requests of each batch from now on, turning the rest away.
    pub fn run_at_once(&self, at_once: usize) {
        self.lock().at_once = Some(at_once);
    }

    /// Has requests meet `failure` from now on, until [`heal`](Self::heal), before any it met before.
    pub fn fail(&self, failure: Failure) {
        self.lock().failures.insert(0, failure);
    }

    /// Answers every request as it should again.
    pub fn heal(&self) {
        self.lock().failures.clear();
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }
}

impl State {
    fn name(&mut self, prefix: &str) -> String {
        self.next += 1;
        format!("{prefix}{}", self.next - 1)
    }

    fn make_folder(&mut self, id: &str, name: &str, parent: &str, searches: bool) {
        self.folders.push(Folder {
            id: id.to_owned(),
            name: name.to_owned(),
            parent: Some(parent.to_owned()),
            well_known: None,
            hidden: false,
            searches,
        });
    }

    /// The id of the folder `name` calls: its id, or its well-known name.
    fn folder_id(&self, name: &str) -> Option<String> {
        self.folders
            .iter()
            .find(|folder| folder.id == name || folder.well_known == Some(name))
            .map(|folder| folder.id.clone())
    }

    fn add(&mut self, kept: Kept) -> String {
        let id = self.name("m");
        let folder = kept.folder.clone();
        self.messages.insert(id.clone(), kept);
        self.record(&id, What::Came { folder });
        id
    }

    /// Changes `fields` of message `id` by `change`: whether Graph has it.
    fn change(&mut self, id: &str, fields: &[&'static str], change: impl FnOnce(&mut Kept)) -> bool {
        let Some(kept) = self.messages.get_mut(id) else { return false };
        change(kept);
        let folder = kept.folder.clone();
        self.record(id, What::Fields { folder, fields: fields.iter().copied().collect() });
        true
    }

    /// Moves message `id` to `folder`: whether Graph has it.
    fn file(&mut self, id: &str, folder: &str) -> bool {
        let Some(kept) = self.messages.get_mut(id) else { return false };
        let from = std::mem::replace(&mut kept.folder, folder.to_owned());
        if from != folder {
            self.record(id, What::Left { from, to: Some(folder.to_owned()) });
        }
        true
    }

    /// Lets go of message `id`: whether Graph had it.
    fn purge(&mut self, id: &str) -> bool {
        let Some(kept) = self.messages.remove(id) else { return false };
        self.record(id, What::Left { from: kept.folder, to: None });
        true
    }

    /// How many of what a list holds the page asked for now has, asked for `top`: none, now and then, on the
    /// first, which no link led to.
    fn fits(&self, top: usize, by_link: bool) -> usize {
        match self.asked.len() % 3 {
            _ if !self.is_sparing => top,
            0 if !by_link => 0,
            1 => top.div_ceil(2),
            _ => top,
        }
    }

    fn record(&mut self, id: &str, what: What) {
        self.seq += 1;
        self.clock += SignedDuration::from_secs(1);
        self.changes.push(Change { seq: self.seq, at: self.clock, id: id.to_owned(), what });
    }

    /// The changes to message `id` that its version tells of: any but its being read, which Exchange keeps
    /// with the folder.
    fn versions(&self, id: &str) -> impl DoubleEndedIterator<Item = &Change> {
        let tells = |change: &&Change| match &change.what {
            What::Fields { fields, .. } => fields.iter().any(|field| *field != "isRead"),
            What::Came { .. } | What::Left { .. } => true,
        };
        self.changes.iter().filter(move |change| change.id == id).filter(tells)
    }

    /// The version message `id` is.
    fn version(&self, id: &str) -> String {
        format!("CQAAABYA{}", self.versions(id).next_back().map_or(0, |change| change.seq))
    }

    /// When message `id` was made.
    fn created(&self, id: &str) -> Timestamp {
        self.versions(id).next().map_or(Timestamp::UNIX_EPOCH, |change| change.at)
    }

    /// When message `id` was last changed.
    fn modified(&self, id: &str) -> Timestamp {
        self.versions(id).next_back().map_or(Timestamp::UNIX_EPOCH, |change| change.at)
    }
}

fn refusal(status: u16, json: &str) -> Response {
    Response { status, content_type: Some(JSON.to_owned()), retry_after: None, body: json.as_bytes().to_vec() }
}

/// The conversation Outlook files the message `source` is in under: one of its own, named by the
/// first message the conversation started from.
pub(super) fn conversation(source: &[u8]) -> Option<String> {
    let summary = HeaderSummary::of_message(source);
    let root = summary.references.into_iter().next().or(summary.in_reply_to).or(summary.message_id);
    root.map(|root| format!("conv:{root}"))
}

impl Http for Graph {
    fn send(&self, request: &Request) -> Result<Response, FetchError> {
        documented::hold(request);
        let mut state = self.lock();
        if request.url == client(String::new()).token {
            state.trades += 1;
            let tokens = format!(r#"{{"access_token":"token-{}","expires_in":3600}}"#, state.trades);
            return Ok(Response {
                status: 200,
                content_type: Some(JSON.to_owned()),
                retry_after: None,
                body: tokens.into_bytes(),
            });
        }
        state.asked.push(request.clone());
        let met = failing::meet(&mut state.failures, request, false);
        if let Some(met) = met {
            if met.done {
                routes::answer(&mut state, request);
            }
            return met.answer;
        }
        let authorization = request.headers.iter().find(|(name, _)| *name == "Authorization");
        if request.url.starts_with(UPLOADS) {
            return Ok(routes::upload(&mut state, request, authorization.is_some()));
        }
        if !authorization.is_some_and(|(_, value)| value.starts_with("Bearer token-")) {
            let refused = r#"{"error":{"code":"InvalidAuthenticationToken","message":"Access token is empty."}}"#;
            return Ok(refusal(401, refused));
        }
        Ok(routes::answer(&mut state, request))
    }
}

const JSON: &str = "application/json; charset=utf-8";

/// The account on `graph`, signed in with a refresh token kept in memory.
pub(crate) fn account(graph: &Arc<Graph>) -> GraphAccount {
    account_over(graph.clone(), Stopwatch::new())
}

/// The account on the Outlook `http` leads to, signed in as [`account`] is, whose waits `timer` counts.
pub(crate) fn account_over(http: Arc<dyn Http>, timer: Arc<Stopwatch>) -> GraphAccount {
    struct Kept;
    impl Keep for Kept {
        fn read(&self) -> Result<Grant, ServerError> {
            Ok(Grant { client: client("ore".to_owned()), refresh: Secret::new("refresh") })
        }
        fn replace(&self, _: &Grant, _: &Secret) -> Result<bool, ServerError> {
            Ok(true)
        }
    }
    let clock: Clock = Arc::new(|| Timestamp::from_second(1_800_000_000).unwrap());
    let tokens = AccessTokens::new(http.clone(), Kept, clock);
    GraphAccount::new(http, Arc::new(tokens), timer)
}

/// A message the account sends to Ploy, blind copied to Anan, carrying `files`, as built to go.
pub(crate) fn note(files: Vec<ore_core::OutgoingAttachment>) -> Built {
    built(OutgoingMessage { attachments: files, ..lunch() })
}

/// [`note`], showing `pictures` in its text.
pub(crate) fn note_showing(
    pictures: Vec<ore_core::InlineImage>,
    files: Vec<ore_core::OutgoingAttachment>,
) -> OutgoingMessage {
    let shown: String = pictures.iter().map(|p| format!("<img src=\"cid:{}\">", p.content_id)).collect();
    OutgoingMessage { html: Some(format!("<p>Noon?</p>{shown}")), pictures, attachments: files, ..lunch() }
}

/// What the account writes to Ploy, blind copied to Anan.
fn lunch() -> OutgoingMessage {
    OutgoingMessage {
        from: Address::new("Me", "me@outlook.com"),
        to: vec![Address::new("Ploy", "ploy@example.com")],
        bcc: vec![Address::new("Anan", "anan@example.org")],
        subject: "Lunch".to_owned(),
        text: "Noon at the usual place?".to_owned(),
        ..OutgoingMessage::default()
    }
}

/// `message` as built to go.
pub(crate) fn built(message: OutgoingMessage) -> Built {
    let date = Timestamp::from_second(1_796_428_800).unwrap();
    builder::build(&message, Purpose::Transmission, Stamp { date, unique: 1 })
}

/// A message from `from` to the account, with `subject` and the Message-ID `message_id`, as RFC 5322
/// source.
pub(crate) fn message(from: &str, subject: &str, message_id: &str) -> Vec<u8> {
    format!(
        "From: {from}\r\nTo: Me <me@outlook.com>\r\nSubject: {subject}\r\nDate: Mon, 7 Dec 2026 09:00:00 +0700\r\n\
         Message-ID: <{message_id}>\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nAbout {subject}.\r\n"
    )
    .into_bytes()
}

/// The moment `second`, for when mail came.
pub(crate) fn at(second: i64) -> Timestamp {
    Timestamp::from_second(second).unwrap()
}
