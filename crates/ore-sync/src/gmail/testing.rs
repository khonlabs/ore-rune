//! (Tests only.) Gmail in memory, behind [`Http`]: what Gmail sessions and transports are tried
//! against, with Google's token server beside it. It keeps labels, messages (each its source, the
//! labels it carries, its conversation and when it came), the labels each conversation carries,
//! the history of what changed, drafts and the addresses the account sends as, and answers the
//! API's requests, and batches of them, as Gmail does, as far as Ore asks ([`routes`]), each held to
//! what Google says may be asked ([`spec`]). What tests do to it stands for mail arriving and other
//! devices.
//!
//! Gmail files conversations as well as messages, and its Inbox and other views list
//! conversations by their own labels: a label put on a message goes on its conversation, and comes
//! off the conversation only when the last of its messages carrying it loses it. Gmail runs a
//! batch's requests side by side, so each finds the other messages as they were before the batch:
//! changes asked in one, each taking a label off a message of the same conversation, leave the
//! label on the conversation though none of its messages carries it.

mod finding;
mod routes;
mod spec;
mod uploads;

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE;
use ore_core::{Address, OutgoingMessage, RemoteRef, Stamp, Timestamp};
use ore_mime::builder::{self, Built, Purpose};
use ore_mime::message::ParsedMessage;
use ore_mime::part::{self, Part};
use ore_net::{FetchError, Http, Progress, Request, Response};
use serde_json::{Value, json};

use super::GmailAccount;
use super::labels::DRAFT;
use crate::google::testing::{answer, authorization, token_server, tokens};
use crate::quota::testing::Stopwatch;
pub(crate) use uploads::Break;
use uploads::Upload;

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

/// When it is on Gmail, until a test says: the day its [`note`]s are written.
const DAY: Timestamp = Timestamp::constant(1_796_428_800, 0);

/// Gmail in memory. Clones of the handle are the same Gmail.
pub(crate) struct Gmail {
    state: Mutex<State>,
}

struct State {
    /// What its clock says: when it takes in what comes to it by an upload.
    now: Timestamp,
    /// Each label's id, name and kind (`system`, `user`).
    labels: Vec<(String, String, &'static str)>,
    messages: BTreeMap<String, Kept>,
    /// The labels each conversation carries, by its id.
    threads: BTreeMap<String, BTreeSet<String>>,
    /// While a batch runs, each message's labels as they were before it.
    before_batch: Option<BTreeMap<String, Vec<String>>>,
    /// Each draft's id, with its message's.
    drafts: BTreeMap<String, String>,
    /// The addresses the account sends as, as Gmail lists them.
    send_as: Value,
    history: Vec<Record>,
    history_id: u64,
    /// History up to here is gone: a read from before it is answered 404, or as asking for no
    /// history there is.
    forgotten: u64,
    takes_forgotten_for_invalid: bool,
    /// Whether the first page of a history with anything in it comes empty, naming the next.
    first_page_empty: bool,
    /// The last record the history shows, while it is behind its own number.
    shown_to: Option<u64>,
    /// The number the next message, thread or draft is named by.
    next: u64,
    /// Every request to Gmail itself, batches whole.
    asked: Vec<Request>,
    /// What requests to Gmail meet instead of their answers, when set: a refusal, or a connection
    /// that fails.
    failure: Option<Result<Response, FetchError>>,
    /// The messages Gmail fails to describe, by their ids.
    undescribed: BTreeSet<String>,
    /// The messages Gmail's lists pass over, by their ids.
    passed_over: BTreeSet<String>,
    /// The messages Gmail lists before all others, however old, by their ids.
    listed_first: BTreeSet<String>,
    /// Whether Gmail turns down searches by Message-ID.
    refuses_message_ids: bool,
    /// The message deleted as the next upload comes.
    deleted_before_upload: Option<String>,
    /// The uploads opened, by the names their places have.
    uploads: BTreeMap<String, Upload>,
    /// What the next requests at an upload's place meet, one each.
    breaks: VecDeque<Break>,
    /// How many access tokens the token server has handed out.
    trades: u32,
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

/// One change in the history: what happened to `message`, in `thread`.
#[derive(Clone)]
struct Record {
    id: u64,
    kind: Kind,
    message: String,
    thread: String,
}

#[derive(Clone)]
enum Kind {
    Added,
    Deleted,
    LabelsAdded(Vec<String>),
    LabelsRemoved(Vec<String>),
    /// It says nothing of what happened.
    Untold,
}

impl Gmail {
    /// Gmail for an account with nothing in it yet, its history at 100.
    pub fn new() -> Arc<Self> {
        let labels = SYSTEM.iter().map(|id| ((*id).to_owned(), (*id).to_owned(), "system")).collect();
        let state = State {
            now: DAY,
            labels,
            messages: BTreeMap::new(),
            threads: BTreeMap::new(),
            before_batch: None,
            drafts: BTreeMap::new(),
            send_as: json!([{ "sendAsEmail": "me@gmail.com", "displayName": "", "isPrimary": true }]),
            history: Vec::new(),
            history_id: 100,
            forgotten: 0,
            takes_forgotten_for_invalid: false,
            first_page_empty: false,
            shown_to: None,
            next: 1,
            asked: Vec::new(),
            failure: None,
            undescribed: BTreeSet::new(),
            passed_over: BTreeSet::new(),
            listed_first: BTreeSet::new(),
            refuses_message_ids: false,
            deleted_before_upload: None,
            uploads: BTreeMap::new(),
            breaks: VecDeque::new(),
            trades: 0,
        };
        Arc::new(Self { state: Mutex::new(state) })
    }

    /// Its clock says `now`.
    pub fn is_at(&self, now: Timestamp) {
        self.lock().now = now;
    }

    /// A label of the person's, `name` nested by `/`.
    pub fn label(&self, id: &str, name: &str) {
        self.lock().labels.push((id.to_owned(), name.to_owned(), "user"));
    }

    /// Removes the person's label `id`, as they do on Gmail's page: it comes off every message
    /// carrying it, which no record of the history says.
    pub fn remove_label(&self, id: &str) {
        let mut state = self.lock();
        state.labels.retain(|(label, _, _)| label != id);
        for kept in state.messages.values_mut() {
            kept.labels.retain(|label| label != id);
        }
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

    /// Does `change`, the history naming the messages it touches without a word of what happened to
    /// them, as Gmail's records now and then do.
    pub fn untold<T>(&self, change: impl FnOnce(&Self) -> T) -> T {
        let before = self.lock().history_id;
        let done = change(self);
        for record in self.lock().history.iter_mut().filter(|record| record.id > before) {
            record.kind = Kind::Untold;
        }
        done
    }

    /// Does `change` with no record of the history to say so, as if Gmail had lost it.
    pub fn unsaid<T>(&self, change: impl FnOnce(&Self) -> T) -> T {
        let before = self.lock().history_id;
        let done = change(self);
        self.lock().history.retain(|record| record.id <= before);
        done
    }

    /// Deletes message `id` for good, as another device does.
    pub fn delete(&self, id: &str) {
        self.lock().delete(id);
    }

    /// Deletes message `id` for good as the next upload comes, as another device does between what Ore
    /// asks to find its conversation and what it hands over.
    pub fn delete_before_upload(&self, id: &str) {
        self.lock().deleted_before_upload = Some(id.to_owned());
    }

    /// Has the first page of the history hold nothing but the token of the next, as a page of any
    /// of Gmail's lists may.
    pub fn leave_first_history_page_empty(&self) {
        self.lock().first_page_empty = true;
    }

    /// Has the history show no record of what happens from now on, its number counting it all the
    /// same, until it [catches up](Self::let_history_catch_up): as Gmail's does for a few seconds
    /// now and then.
    pub fn let_history_fall_behind(&self) {
        let mut state = self.lock();
        let now = state.history_id;
        state.shown_to.get_or_insert(now);
    }

    /// Has the history show every record it holds.
    pub fn let_history_catch_up(&self) {
        self.lock().shown_to = None;
    }

    /// Forgets the history so far, as Gmail does after a while: a read from before now is
    /// answered 404.
    pub fn forget_history(&self) {
        let mut state = self.lock();
        state.forgotten = state.history_id;
        state.history.clear();
    }

    /// Forgets the history so far, a read from before now being answered 400, as Gmail doesn't rule
    /// out: it says it answers one 404 “typically”.
    pub fn take_history_for_invalid(&self) {
        self.forget_history();
        self.lock().takes_forgotten_for_invalid = true;
    }

    /// Forgets the history so far, and where it stands now with it: a read from there is answered
    /// 404 too, until something more changes.
    pub fn lose_history(&self) {
        self.forget_history();
        self.lock().forgotten += 1;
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

    /// The labels conversation `thread` carries: where Gmail's Inbox and its other views of
    /// conversations list it.
    pub fn thread_labels(&self, thread: &str) -> Vec<String> {
        self.lock().threads.get(thread).map(|labels| labels.iter().cloned().collect()).unwrap_or_default()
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
        let refusal =
            Response { status, content_type: Some(JSON.to_owned()), retry_after: None, body: json.as_bytes().to_vec() };
        self.lock().failure = Some(Ok(refusal));
    }

    /// Fails every request with `error` from now on, until [`heal`](Self::heal).
    pub fn cut_off(&self, error: FetchError) {
        self.lock().failure = Some(Err(error));
    }

    /// Has the next requests at the place of an upload, handing a message over or asking how far it has
    /// come, each meet the next of `breaks`.
    pub fn break_uploads(&self, breaks: impl IntoIterator<Item = Break>) {
        self.lock().breaks.extend(breaks);
    }

    /// Lets go of every upload it has, as it does of each a week after it opened.
    pub fn forget_uploads(&self) {
        self.lock().uploads.clear();
    }

    /// Fails each request for message `id` alone from now on, until [`heal`](Self::heal), as Gmail
    /// does over a message it has trouble with.
    pub fn fail_on(&self, id: &str) {
        self.lock().undescribed.insert(id.to_owned());
    }

    /// Leaves message `id` out of every list from now on, until [`heal`](Self::heal), as Gmail does
    /// one that moves from a page to the next while they are read.
    pub fn pass_over(&self, id: &str) {
        self.lock().passed_over.insert(id.to_owned());
    }

    /// Turns down every search by Message-ID from now on, until [`heal`](Self::heal).
    pub fn refuse_searches_by_message_id(&self) {
        self.lock().refuses_message_ids = true;
    }

    /// Lists message `id` before all others from now on, however old it is, as Gmail's lists, newest
    /// first, now and then have an old one among the new.
    pub fn list_first(&self, id: &str) {
        self.lock().listed_first.insert(id.to_owned());
    }

    /// Answers every request as it should again.
    pub fn heal(&self) {
        let mut state = self.lock();
        state.failure = None;
        state.undescribed.clear();
        state.passed_over.clear();
        state.listed_first.clear();
        state.refuses_message_ids = false;
        state.shown_to = None;
        state.breaks.clear();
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

    /// `source`, given to Gmail to send, as Gmail sends and keeps it: under a Message-ID of Gmail's
    /// own, the one it came with kept beside it.
    fn renamed(&mut self, source: &[u8]) -> Vec<u8> {
        let source = String::from_utf8_lossy(source).into_owned();
        let own = format!("Message-ID: <CA{}@mail.gmail.com>\r\nX-Google-Original-Message-ID: ", self.next);
        source.replacen("Message-ID: ", &own, 1).into_bytes()
    }

    fn name(&mut self, prefix: &str) -> String {
        self.next += 1;
        format!("{prefix}{}", self.next - 1)
    }

    fn add(&mut self, source: Vec<u8>, labels: Vec<String>, received: Timestamp, thread: String) -> String {
        let id = self.name("m");
        self.threads.entry(thread.clone()).or_default().extend(labels.iter().cloned());
        self.messages.insert(id.clone(), Kept { thread, labels, source, received, changed: 0 });
        self.record(&id, Kind::Added);
        id
    }

    /// Puts `add` on message `id` and its conversation and takes `remove` off, recording what
    /// changed.
    fn relabel(&mut self, id: &str, add: &[String], remove: &[String]) {
        let Some(kept) = self.messages.get_mut(id) else { return };
        let added: Vec<String> = add.iter().filter(|label| !kept.labels.contains(label)).cloned().collect();
        let removed: Vec<String> = remove.iter().filter(|label| kept.labels.contains(label)).cloned().collect();
        kept.labels.extend(added.iter().cloned());
        kept.labels.retain(|label| !removed.contains(label));
        if removed.iter().any(|label| label == DRAFT) {
            self.drafts.retain(|_, message| message != id);
        }
        let thread = kept.thread.clone();
        self.threads.entry(thread.clone()).or_default().extend(added.iter().cloned());
        self.unthread(id, &thread, &removed);
        if !added.is_empty() {
            self.record(id, Kind::LabelsAdded(added));
        }
        if !removed.is_empty() {
            self.record(id, Kind::LabelsRemoved(removed));
        }
    }

    fn delete(&mut self, id: &str) {
        let Some(kept) = self.messages.get(id) else { return };
        let (thread, labels) = (kept.thread.clone(), kept.labels.clone());
        self.record(id, Kind::Deleted);
        self.messages.remove(id);
        self.drafts.retain(|_, message| message != id);
        self.unthread(id, &thread, &labels);
        if !self.messages.values().any(|kept| kept.thread == thread) {
            self.threads.remove(&thread);
        }
    }

    /// Takes `labels`, just taken off message `id`, off its conversation `thread` too, but those
    /// another of the conversation's messages carries, as the request finds them: before the batch
    /// it runs in, when it runs in one.
    fn unthread(&mut self, id: &str, thread: &str, labels: &[String]) {
        let before_batch = self.before_batch.as_ref();
        let others: Vec<&Vec<String>> = self
            .messages
            .iter()
            .filter(|(other, kept)| *other != id && kept.thread == thread)
            .map(|(other, kept)| before_batch.and_then(|before| before.get(other)).unwrap_or(&kept.labels))
            .collect();
        let lost: Vec<String> =
            labels.iter().filter(|label| !others.iter().any(|carried| carried.contains(label))).cloned().collect();
        if let Some(carried) = self.threads.get_mut(thread) {
            carried.retain(|label| !lost.contains(label));
        }
    }

    fn record(&mut self, id: &str, kind: Kind) {
        self.history_id += 1;
        let Some(kept) = self.messages.get_mut(id) else { return };
        kept.changed = self.history_id;
        let record = Record { id: self.history_id, kind, message: id.to_owned(), thread: kept.thread.clone() };
        self.history.push(record);
    }

    /// Whether Gmail has message `id` and fails to describe it.
    fn fails_on(&self, id: &str) -> bool {
        self.undescribed.contains(id) && self.messages.contains_key(id)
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
                message["sizeEstimate"] = json!(kept.source.len());
                message["payload"] = payload(&part::parse(&kept.source));
                if format == "metadata" {
                    let parts = ["partId", "filename", "body", "parts"];
                    parts.iter().for_each(|part| drop(message["payload"].as_object_mut().unwrap().remove(*part)));
                }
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
        self.answer(request, |state, content_type| {
            Ok(routes::answer(state, request.method, &request.url, content_type, &request.body))
        })
    }

    fn upload(&self, request: &Request) -> Result<Progress, FetchError> {
        self.answer(request, |state, _| uploads::answer(state, request))
    }
}

impl Gmail {
    /// What comes back for `request`, which Gmail does as `does` once nothing stops it: signed in, and
    /// no failure that a test set in the way.
    fn answer<T: From<Response>>(
        &self,
        request: &Request,
        does: impl FnOnce(&mut State, Option<&str>) -> Result<T, FetchError>,
    ) -> Result<T, FetchError> {
        let mut state = self.lock();
        if let Some(traded) = token_server(request, &mut state.trades) {
            return Ok(traded.into());
        }
        state.asked.push(request.clone());
        if let Some(failure) = &state.failure {
            return failure.clone().map(T::from);
        }
        if !authorization(request).is_some_and(|value| value.starts_with("Bearer token-")) {
            return Ok(answer(401, "{}").into());
        }
        does(&mut state, header(request, "Content-Type"))
    }
}

/// What the header field `name` of `request` says.
fn header<'a>(request: &'a Request, name: &str) -> Option<&'a str> {
    request.headers.iter().find(|(named, _)| *named == name).map(|(_, value)| value.as_str())
}

const JSON: &str = "application/json; charset=UTF-8";

/// The account on `gmail`, signed in with a refresh token kept in memory.
pub(crate) fn account(gmail: &Arc<Gmail>) -> GmailAccount {
    account_over(gmail.clone())
}

/// The account on the Gmail `http` leads to, signed in as [`account`] is.
pub(crate) fn account_over(http: Arc<dyn Http>) -> GmailAccount {
    GmailAccount::new(http.clone(), tokens(http), Stopwatch::new(), "me@gmail.com".to_owned())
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
    builder::build(&message, Purpose::Transmission, Stamp { date: DAY, unique: 1 })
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
