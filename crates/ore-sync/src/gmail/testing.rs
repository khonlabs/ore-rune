//! (Tests only.) Gmail in memory, behind [`Http`]: what Gmail sessions and transports are tried
//! against, with Google's token server beside it. It keeps labels, messages (each its source, the
//! labels it carries, its conversation and when it came), the history of what changed, drafts and
//! the addresses the account sends as, and answers the API's requests, and batches of them, as
//! Gmail does, as far as Ore asks ([`routes`]). What tests do to it stands for mail arriving and
//! other devices.

mod finding;
mod routes;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE;
use ore_core::{Address, OutgoingMessage, RemoteRef, Secret, ServerError, Stamp, Timestamp};
use ore_mime::builder::{self, Built, Purpose};
use ore_mime::message::ParsedMessage;
use ore_mime::part::{self, Part};
use ore_net::{FetchError, Http, Request, Response};
use ore_oauth::{AccessTokens, Clock, Keep};
use serde_json::{Value, json};

use super::{GmailAccount, client};

/// Gmail's own labels, as it lists them for every account.
const SYSTEM: [&str; 14] = [
    "INBOX",
    "SENT",
    "DRAFT",
    "SPAM",
    "TRASH",
    "UNREAD",
    "STARRED",
    "IMPORTANT",
    "CHAT",
    "CATEGORY_PERSONAL",
    "CATEGORY_SOCIAL",
    "CATEGORY_PROMOTIONS",
    "CATEGORY_UPDATES",
    "CATEGORY_FORUMS",
];

/// Gmail in memory. Clones of the handle are the same Gmail.
pub(crate) struct Gmail {
    state: Mutex<State>,
}

struct State {
    /// Each label's id, name and kind (`system`, `user`).
    labels: Vec<(String, String, &'static str)>,
    messages: BTreeMap<String, Kept>,
    /// Each draft's id, with its message's.
    drafts: BTreeMap<String, String>,
    /// The addresses the account sends as, as Gmail lists them.
    send_as: Value,
    history: Vec<Record>,
    history_id: u64,
    /// History up to here is gone: a read from before it is answered 404.
    forgotten: u64,
    /// The number the next message, thread or draft is named by.
    next: u64,
    /// Every request to Gmail itself, batches whole.
    asked: Vec<Request>,
    /// What requests to Gmail meet instead of their answers, when set.
    failure: Option<Failure>,
    /// How many access tokens the token server has handed out.
    trades: u32,
}

/// What requests to Gmail meet instead of their answers: a refusal, or a connection that fails.
struct Failure {
    meets: Meets,
    answer: Result<Response, FetchError>,
}

/// Which requests a failure meets.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Meets {
    Every,
    /// Only those uploading a whole message.
    Uploads,
}

impl Failure {
    fn meets(&self, request: &Request) -> bool {
        match self.meets {
            Meets::Every => true,
            Meets::Uploads => request.url.contains("/upload/"),
        }
    }
}

/// A message as Gmail keeps it.
struct Kept {
    thread: String,
    labels: Vec<String>,
    source: Vec<u8>,
    received: Timestamp,
    /// The last record of the history that touched it.
    changed: u64,
}

/// One change in the history: what happened to `message`, in `thread`, leaving it with `labels`.
#[derive(Clone)]
struct Record {
    id: u64,
    kind: Kind,
    message: String,
    thread: String,
    labels: Vec<String>,
}

#[derive(Clone)]
enum Kind {
    Added,
    Deleted,
    LabelsAdded(Vec<String>),
    LabelsRemoved(Vec<String>),
}

impl Gmail {
    /// Gmail for an account with nothing in it yet, its history at 100.
    pub fn new() -> Arc<Self> {
        let labels = SYSTEM.iter().map(|id| ((*id).to_owned(), (*id).to_owned(), "system")).collect();
        let state = State {
            labels,
            messages: BTreeMap::new(),
            drafts: BTreeMap::new(),
            send_as: json!([{ "sendAsEmail": "me@gmail.com", "displayName": "", "isPrimary": true }]),
            history: Vec::new(),
            history_id: 100,
            forgotten: 0,
            next: 1,
            asked: Vec::new(),
            failure: None,
            trades: 0,
        };
        Arc::new(Self { state: Mutex::new(state) })
    }

    /// A label of the person's, `name` nested by `/`.
    pub fn label(&self, id: &str, name: &str) {
        self.lock().labels.push((id.to_owned(), name.to_owned(), "user"));
    }

    /// Takes `source` in at `received` under `labels`, as mail arriving: its id. A reply to a
    /// message Gmail has joins its conversation.
    pub fn put(&self, source: &[u8], labels: &[&str], received: Timestamp) -> String {
        let mut state = self.lock();
        let thread = state.thread_answered(source);
        state.add(source.to_vec(), labels.iter().map(|label| (*label).to_owned()).collect(), received, thread)
    }

    /// The addresses the account sends as from now on, as Gmail lists them: `send_as`, a JSON
    /// array. Gmail's own list holds the account's address, `me@gmail.com`.
    pub fn send_as(&self, send_as: Value) {
        self.lock().send_as = send_as;
    }

    /// Puts `add` on message `id` and takes `remove` off it, as another device does.
    pub fn relabel(&self, id: &str, add: &[&str], remove: &[&str]) {
        let strings = |labels: &[&str]| labels.iter().map(|label| (*label).to_owned()).collect::<Vec<_>>();
        self.lock().relabel(id, &strings(add), &strings(remove));
    }

    /// Deletes message `id` for good, as another device does.
    pub fn delete(&self, id: &str) {
        self.lock().delete(id);
    }

    /// Forgets the history so far, as Gmail does after a while: a read from before now is
    /// answered 404.
    pub fn forget_history(&self) {
        let mut state = self.lock();
        state.forgotten = state.history_id;
        state.history.clear();
    }

    pub fn labels_of(&self, id: &str) -> Option<Vec<String>> {
        self.lock().messages.get(id).map(|kept| kept.labels.clone())
    }

    pub fn source_of(&self, id: &str) -> Option<Vec<u8>> {
        self.lock().messages.get(id).map(|kept| kept.source.clone())
    }

    pub fn thread_of(&self, id: &str) -> Option<String> {
        self.lock().messages.get(id).map(|kept| kept.thread.clone())
    }

    /// Every message's id, by when it came.
    pub fn ids(&self) -> Vec<String> {
        let state = self.lock();
        let mut ids: Vec<(&Timestamp, &String)> =
            state.messages.iter().map(|(id, kept)| (&kept.received, id)).collect();
        ids.sort();
        ids.into_iter().map(|(_, id)| id.clone()).collect()
    }

    /// Each draft's id, with its message's.
    pub fn drafts(&self) -> Vec<(String, String)> {
        self.lock().drafts.iter().map(|(draft, message)| (draft.clone(), message.clone())).collect()
    }

    /// Every request to Gmail itself so far, batches whole.
    pub fn asked(&self) -> Vec<Request> {
        self.lock().asked.clone()
    }

    /// Answers every request with `status` and `json` from now on, until [`heal`](Self::heal).
    pub fn fail_with(&self, status: u16, json: &str) {
        let refusal = Response { status, content_type: Some(JSON.to_owned()), body: json.as_bytes().to_vec() };
        self.lock().failure = Some(Failure { meets: Meets::Every, answer: Ok(refusal) });
    }

    /// Fails every request with `error` from now on, until [`heal`](Self::heal).
    pub fn cut_off(&self, error: FetchError) {
        self.lock().failure = Some(Failure { meets: Meets::Every, answer: Err(error) });
    }

    /// Fails each upload of a whole message with `error` from now on, until [`heal`](Self::heal),
    /// answering the rest as it should.
    pub fn cut_off_uploads(&self, error: FetchError) {
        self.lock().failure = Some(Failure { meets: Meets::Uploads, answer: Err(error) });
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
    /// The conversation a message answering in `source` joins: its original's, else a new one.
    fn thread_answered(&mut self, source: &[u8]) -> String {
        let summary = ParsedMessage::parse(source).summary();
        let original = summary.in_reply_to.and_then(|id| {
            self.messages
                .values()
                .find(|kept| ParsedMessage::parse(&kept.source).summary().message_id == Some(id.clone()))
        });
        match original {
            Some(kept) => kept.thread.clone(),
            None => self.name("t"),
        }
    }

    fn name(&mut self, prefix: &str) -> String {
        self.next += 1;
        format!("{prefix}{}", self.next - 1)
    }

    fn add(&mut self, source: Vec<u8>, labels: Vec<String>, received: Timestamp, thread: String) -> String {
        let id = self.name("m");
        self.messages.insert(id.clone(), Kept { thread, labels, source, received, changed: 0 });
        self.record(&id, Kind::Added);
        id
    }

    /// Puts `add` on message `id` and takes `remove` off, recording what changed.
    fn relabel(&mut self, id: &str, add: &[String], remove: &[String]) {
        let Some(kept) = self.messages.get_mut(id) else { return };
        let added: Vec<String> = add.iter().filter(|label| !kept.labels.contains(label)).cloned().collect();
        let removed: Vec<String> = remove.iter().filter(|label| kept.labels.contains(label)).cloned().collect();
        kept.labels.extend(added.iter().cloned());
        kept.labels.retain(|label| !removed.contains(label));
        if !added.is_empty() {
            self.record(id, Kind::LabelsAdded(added));
        }
        if !removed.is_empty() {
            self.record(id, Kind::LabelsRemoved(removed));
        }
    }

    fn delete(&mut self, id: &str) {
        if self.messages.contains_key(id) {
            self.record(id, Kind::Deleted);
            self.messages.remove(id);
            self.drafts.retain(|_, message| message != id);
        }
    }

    fn record(&mut self, id: &str, kind: Kind) {
        self.history_id += 1;
        let Some(kept) = self.messages.get_mut(id) else { return };
        kept.changed = self.history_id;
        let record = Record {
            id: self.history_id,
            kind,
            message: id.to_owned(),
            thread: kept.thread.clone(),
            labels: kept.labels.clone(),
        };
        self.history.push(record);
    }

    /// Message `id` as Gmail describes it in `format`.
    fn describe(&self, id: &str, format: &str) -> Option<Value> {
        let kept = self.messages.get(id)?;
        let mut message = json!({ "id": id, "threadId": kept.thread, "labelIds": kept.labels, "historyId": kept.changed.to_string() });
        match format {
            "minimal" => {}
            "raw" => message["raw"] = json!(URL_SAFE.encode(&kept.source)),
            _ => {
                let listed = ParsedMessage::parse(&kept.source).listed(RemoteRef::new(id), kept.received);
                message["snippet"] = json!(escaped(&listed.preview));
                message["internalDate"] = json!(kept.received.as_millisecond().to_string());
                message["payload"] = payload(&part::parse(&kept.source));
            }
        }
        Some(message)
    }
}

/// `part` as Gmail describes a message's MIME tree: headers and sizes, no bodies.
fn payload(part: &Part<'_>) -> Value {
    let headers: Vec<Value> =
        part.headers.fields().iter().map(|field| json!({ "name": field.name, "value": field.value })).collect();
    json!({
        "partId": part.id,
        "mimeType": part.mime_type(),
        "filename": part.sent_filename().unwrap_or_default(),
        "headers": headers,
        "body": { "size": if part.is_multipart() { 0 } else { part.decoded_len() } },
        "parts": part.children.iter().map(payload).collect::<Vec<_>>(),
    })
}

/// `text` HTML-escaped, as Gmail's snippets are.
fn escaped(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('\'', "&#39;").replace('"', "&quot;")
}

impl Http for Gmail {
    fn send(&self, request: &Request) -> Result<Response, FetchError> {
        let mut state = self.lock();
        if request.url == client(String::new(), None).token {
            state.trades += 1;
            let tokens = format!(r#"{{"access_token":"token-{}","expires_in":3600}}"#, state.trades);
            return Ok(Response { status: 200, content_type: Some(JSON.to_owned()), body: tokens.into_bytes() });
        }
        state.asked.push(request.clone());
        if let Some(failure) = state.failure.as_ref().filter(|failure| failure.meets(request)) {
            return failure.answer.clone();
        }
        let signed_in =
            request.headers.iter().any(|(name, value)| *name == "Authorization" && value.starts_with("Bearer token-"));
        if !signed_in {
            return Ok(Response { status: 401, content_type: Some(JSON.to_owned()), body: b"{}".to_vec() });
        }
        let content_type =
            request.headers.iter().find(|(name, _)| *name == "Content-Type").map(|(_, value)| value.as_str());
        Ok(routes::answer(&mut state, request.method, &request.url, content_type, &request.body))
    }
}

const JSON: &str = "application/json; charset=UTF-8";

/// The account on `gmail`, signed in with a refresh token kept in memory.
pub(crate) fn account(gmail: &Arc<Gmail>) -> GmailAccount {
    struct Kept;
    impl Keep for Kept {
        fn read(&self) -> Result<Secret, ServerError> {
            Ok(Secret::new("refresh"))
        }
        fn replace(&self, _: &Secret) -> Result<(), ServerError> {
            Ok(())
        }
    }
    let clock: Clock = Arc::new(|| Timestamp::from_second(1_800_000_000).unwrap());
    let tokens = AccessTokens::new(client("ore".to_owned(), None), gmail.clone(), Kept, clock);
    GmailAccount::new(gmail.clone(), Arc::new(tokens), "me@gmail.com".to_owned())
}

/// A message the account sends from `from` to Ploy, blind copied to Anan, as built to go.
pub(crate) fn note(from: &str) -> Built {
    let message = OutgoingMessage {
        from: Address::new("Me", from),
        to: vec![Address::new("Ploy", "ploy@example.com")],
        bcc: vec![Address::new("Anan", "anan@example.org")],
        subject: "Lunch".to_owned(),
        text: "Noon at the usual place?".to_owned(),
        ..OutgoingMessage::default()
    };
    let date = Timestamp::from_second(1_796_428_800).unwrap();
    builder::build(&message, Purpose::Transmission, Stamp { date, unique: 1 })
}

/// A message from `from` to the account, with `subject` and the Message-ID `message_id`, as RFC 5322
/// source.
pub(crate) fn message(from: &str, subject: &str, message_id: &str) -> Vec<u8> {
    format!(
        "From: {from}\r\nTo: Me <me@gmail.com>\r\nSubject: {subject}\r\nDate: Mon, 7 Dec 2026 09:00:00 +0700\r\n\
         Message-ID: <{message_id}>\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nAbout {subject}.\r\n"
    )
    .into_bytes()
}
