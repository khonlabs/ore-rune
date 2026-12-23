//! (Tests only.) Outlook in memory, behind [`Http`]: what Graph sessions, transports and watches
//! are tried against, with Microsoft's token server beside it. It keeps folders, messages (each its
//! source, folder, flags, the files added to it and when it came), the changes delta rounds are
//! read from, upload sessions and what it sent, and answers Graph's requests, and batches of them,
//! as Graph does, as far as Ore asks ([`routes`]). What tests do to it stands for mail arriving and
//! other devices.

mod finding;
mod listing;
mod routes;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};

use ore_core::{Address, OutgoingMessage, Secret, ServerError, Stamp, Timestamp};
use ore_mime::builder::{self, Built, Purpose};
use ore_mime::message::HeaderSummary;
use ore_net::{FetchError, Http, Request, Response};
use ore_oauth::{AccessTokens, Clock, Keep};
use serde_json::{Value, json};

use super::{GraphAccount, client};
use crate::quota::testing::Stopwatch;

/// Where upload sessions take files: a host of their own, as Outlook's are.
pub(crate) const UPLOADS: &str = "https://uploads.outlook.test/sessions/";

/// The folders Graph names, as every mailbox has them: each well-known name, the folder's name,
/// and the well-known name of the folder it sits in.
const WELL_KNOWN: [(&str, &str, Option<&str>); 9] = [
    ("msgfolderroot", "Top of Information Store", None),
    ("inbox", "Inbox", Some("msgfolderroot")),
    ("sentitems", "Sent Items", Some("msgfolderroot")),
    ("drafts", "Drafts", Some("msgfolderroot")),
    ("deleteditems", "Deleted Items", Some("msgfolderroot")),
    ("junkemail", "Junk Email", Some("msgfolderroot")),
    ("archive", "Archive", Some("msgfolderroot")),
    ("outbox", "Outbox", Some("msgfolderroot")),
    ("syncissues", "Sync Issues", Some("msgfolderroot")),
];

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
    /// Delta rounds that started before this change are forgotten.
    forgotten: u64,
    /// The number the next message, folder or upload session is named by.
    next: u64,
    uploads: BTreeMap<String, Upload>,
    sent: Vec<Sent>,
    /// Every request to Graph itself, batches whole, and to upload sessions.
    asked: Vec<Request>,
    /// What requests meet instead of their answers, when set.
    failure: Option<Failure>,
    /// How many requests of the batches to come Graph turns away, as too many at once.
    busy: usize,
    /// How many access tokens the token server has handed out.
    trades: u32,
}

/// A folder as Graph keeps it.
struct Folder {
    id: String,
    name: String,
    parent: Option<String>,
    well_known: Option<&'static str>,
}

/// A message as Graph keeps it.
struct Kept {
    folder: String,
    source: Vec<u8>,
    received: Timestamp,
    read: bool,
    flagged: bool,
    draft: bool,
    /// The files added to it after it was made.
    files: Vec<File>,
}

impl Kept {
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

/// One change: message `id` changed, in each of `folders` (the folder it left and the one it is in).
struct Change {
    seq: u64,
    id: String,
    folders: Vec<String>,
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

/// What requests meet instead of their answers: a refusal, or a connection that fails.
struct Failure {
    /// Only requests whose address holds this, when given.
    at: Option<String>,
    answer: Result<Response, FetchError>,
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
            })
            .collect();
        let state = State {
            folders,
            messages: BTreeMap::new(),
            changes: Vec::new(),
            seq: 100,
            forgotten: 0,
            next: 1,
            uploads: BTreeMap::new(),
            sent: Vec::new(),
            asked: Vec::new(),
            failure: None,
            busy: 0,
            trades: 0,
        };
        Arc::new(Self { state: Mutex::new(state) })
    }

    /// A folder of the person's, `id`, named `name`, in folder `parent`.
    pub fn folder(&self, id: &str, name: &str, parent: &str) {
        let folder =
            Folder { id: id.to_owned(), name: name.to_owned(), parent: Some(parent.to_owned()), well_known: None };
        self.lock().folders.push(folder);
    }

    /// Deletes folder `id`, and the mail in it, as another device does.
    pub fn remove_folder(&self, id: &str) {
        let mut state = self.lock();
        let held: Vec<String> =
            state.messages.iter().filter(|(_, kept)| kept.folder == id).map(|(message, _)| message.clone()).collect();
        for message in &held {
            state.delete(message);
        }
        state.folders.retain(|folder| folder.id != id);
    }

    /// Takes `source` in at `received`, unread, into `folder`, as mail arriving: its id.
    pub fn put(&self, source: &[u8], folder: &str, received: Timestamp) -> String {
        let kept = Kept {
            folder: folder.to_owned(),
            source: source.to_vec(),
            received,
            read: false,
            flagged: false,
            draft: false,
            files: Vec::new(),
        };
        self.lock().add(kept)
    }

    /// Marks message `id` read or unread, as another device does.
    pub fn set_read(&self, id: &str, read: bool) {
        self.lock().change(id, |kept| kept.read = read);
    }

    /// Flags message `id` for follow-up or clears it, as another device does.
    pub fn set_flagged(&self, id: &str, flagged: bool) {
        self.lock().change(id, |kept| kept.flagged = flagged);
    }

    /// Makes message `id` a draft, as one the account is writing.
    pub fn set_draft(&self, id: &str) {
        self.lock().change(id, |kept| kept.draft = true);
    }

    /// Has draft `id` say `source` instead, as another device writing on in it does: it keeps its id.
    pub fn rewrite(&self, id: &str, source: &[u8]) {
        self.lock().change(id, |kept| kept.source = source.to_vec());
    }

    /// Moves message `id` to `folder`, as another device does: it keeps its id.
    pub fn move_to(&self, id: &str, folder: &str) {
        self.lock().change(id, |kept| kept.folder = folder.to_owned());
    }

    /// Deletes message `id` for good, as another device does.
    pub fn delete(&self, id: &str) {
        self.lock().delete(id);
    }

    /// Forgets the delta rounds so far, as Graph does after a while: one that started before now
    /// is answered 410.
    pub fn forget_rounds(&self) {
        let mut state = self.lock();
        state.forgotten = state.seq + 1;
    }

    pub fn folder_of(&self, id: &str) -> Option<String> {
        self.lock().messages.get(id).map(|kept| kept.folder.clone())
    }

    /// Whether message `id` is read and flagged.
    pub fn flags_of(&self, id: &str) -> Option<(bool, bool)> {
        self.lock().messages.get(id).map(|kept| (kept.read, kept.flagged))
    }

    pub fn source_of(&self, id: &str) -> Option<Vec<u8>> {
        self.lock().messages.get(id).map(|kept| kept.source.clone())
    }

    pub fn files_of(&self, id: &str) -> Option<Vec<File>> {
        self.lock().messages.get(id).map(|kept| kept.files.clone())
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

    /// Turns away the next `count` requests of batches, as too many at once.
    pub fn busy(&self, count: usize) {
        self.lock().busy = count;
    }

    /// Answers every request with `status` and `json` from now on, until [`heal`](Self::heal).
    pub fn fail_with(&self, status: u16, json: &str) {
        self.lock().failure = Some(Failure { at: None, answer: Ok(refusal(status, json)) });
    }

    /// Answers each request whose address holds `at` with `status` and `json` from now on, until
    /// [`heal`](Self::heal), answering the rest as it should.
    pub fn fail_at(&self, at: &str, status: u16, json: &str) {
        self.lock().failure = Some(Failure { at: Some(at.to_owned()), answer: Ok(refusal(status, json)) });
    }

    /// Fails every request with `error` from now on, until [`heal`](Self::heal).
    pub fn cut_off(&self, error: FetchError) {
        self.lock().failure = Some(Failure { at: None, answer: Err(error) });
    }

    /// Fails each request whose address holds `at` with `error` from now on, until
    /// [`heal`](Self::heal), answering the rest as it should.
    pub fn cut_off_at(&self, at: &str, error: FetchError) {
        self.lock().failure = Some(Failure { at: Some(at.to_owned()), answer: Err(error) });
    }

    /// Answers every request as it should again.
    pub fn heal(&self) {
        self.lock().failure = None;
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
        self.record(&id, vec![folder]);
        id
    }

    /// Changes message `id` by `change`, recording it in the folder it left and the one it is in.
    fn change(&mut self, id: &str, change: impl FnOnce(&mut Kept)) -> bool {
        let Some(kept) = self.messages.get_mut(id) else { return false };
        let before = kept.folder.clone();
        change(kept);
        let mut folders = vec![before];
        if kept.folder != folders[0] {
            folders.push(kept.folder.clone());
        }
        self.record(id, folders);
        true
    }

    fn delete(&mut self, id: &str) -> bool {
        let Some(kept) = self.messages.remove(id) else { return false };
        self.record(id, vec![kept.folder]);
        true
    }

    fn record(&mut self, id: &str, folders: Vec<String>) {
        self.seq += 1;
        self.changes.push(Change { seq: self.seq, id: id.to_owned(), folders });
    }

    /// The version message `id` is, another with each change to it.
    fn version(&self, id: &str) -> Option<String> {
        let last = self.changes.iter().rev().find(|change| change.id == id)?;
        Some(format!("CQAAABYA{}", last.seq))
    }

    /// Message `id` as Graph describes it, with every field Ore asks for.
    fn describe(&self, id: &str) -> Option<Value> {
        let kept = self.messages.get(id)?;
        let summary = HeaderSummary::of_message(&kept.source);
        let recipient =
            |address: &Address| json!({ "emailAddress": { "name": address.name, "address": address.email } });
        let recipients = |addresses: &[Address]| addresses.iter().map(recipient).collect::<Vec<_>>();
        let mut properties = Vec::new();
        let mut property = |id: &str, value: Option<String>| {
            if let Some(value) = value {
                properties.push(json!({ "id": id, "value": value }));
            }
        };
        let bracketed = |ids: &[String]| ids.iter().map(|id| format!("<{id}>")).collect::<Vec<_>>().join(" ");
        property("String 0x1042", summary.in_reply_to.as_ref().map(|id| format!("<{id}>")));
        property("String 0x1039", (!summary.references.is_empty()).then(|| bracketed(&summary.references)));
        property("String {00020386-0000-0000-C000-000000000046} Name X-Ore-Draft-ID", summary.draft_id.clone());
        let header = ore_mime::headers::Headers::parse(&kept.source[..ore_mime::part::header_boundary(&kept.source).0]);
        property("String 0x1045", header.get("List-Unsubscribe").map(str::to_owned));
        property("String {00020386-0000-0000-C000-000000000046} Name List-Id", summary.list_id.clone());
        property("Integer 0xe08", Some(kept.size().to_string()));
        let preview =
            String::from_utf8_lossy(&kept.source[ore_mime::part::header_boundary(&kept.source).1..]).trim().to_owned();
        Some(json!({
            "id": id,
            "parentFolderId": kept.folder,
            "conversationId": conversation(&kept.source),
            "receivedDateTime": kept.received.to_string(),
            "subject": summary.subject,
            "from": summary.from.first().map(recipient),
            "toRecipients": recipients(&summary.to),
            "ccRecipients": recipients(&summary.cc),
            "bccRecipients": recipients(&summary.bcc),
            "replyTo": recipients(&summary.reply_to),
            "internetMessageId": summary.message_id.as_ref().map(|id| format!("<{id}>")),
            "bodyPreview": preview,
            "hasAttachments": summary.likely_has_attachments || !kept.files.is_empty(),
            "isRead": kept.read,
            "isDraft": kept.draft,
            "changeKey": self.version(id),
            "flag": { "flagStatus": if kept.flagged { "flagged" } else { "notFlagged" } },
            "singleValueExtendedProperties": properties,
        }))
    }

    /// Folder `folder` as Graph describes it.
    fn describe_folder(&self, folder: &Folder) -> Value {
        let held = self.messages.values().filter(|kept| kept.folder == folder.id);
        let (total, unread) = held.fold((0, 0), |(total, unread), kept| (total + 1, unread + u64::from(!kept.read)));
        json!({
            "id": folder.id,
            "displayName": folder.name,
            "parentFolderId": folder.parent,
            "childFolderCount": self.folders.iter().filter(|child| child.parent.as_ref() == Some(&folder.id)).count(),
            "totalItemCount": total,
            "unreadItemCount": unread,
        })
    }
}

fn refusal(status: u16, json: &str) -> Response {
    Response { status, content_type: Some(JSON.to_owned()), body: json.as_bytes().to_vec() }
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
        let mut state = self.lock();
        if request.url == client(String::new()).token {
            state.trades += 1;
            let tokens = format!(r#"{{"access_token":"token-{}","expires_in":3600}}"#, state.trades);
            return Ok(Response { status: 200, content_type: Some(JSON.to_owned()), body: tokens.into_bytes() });
        }
        state.asked.push(request.clone());
        let meets = |failure: &&Failure| failure.at.as_ref().is_none_or(|at| request.url.contains(at.as_str()));
        if let Some(failure) = state.failure.as_ref().filter(meets) {
            return failure.answer.clone();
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
        fn read(&self) -> Result<Secret, ServerError> {
            Ok(Secret::new("refresh"))
        }
        fn replace(&self, _: &Secret, _: &Secret) -> Result<bool, ServerError> {
            Ok(true)
        }
    }
    let clock: Clock = Arc::new(|| Timestamp::from_second(1_800_000_000).unwrap());
    let tokens = AccessTokens::new(client("ore".to_owned()), http.clone(), Kept, clock);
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
