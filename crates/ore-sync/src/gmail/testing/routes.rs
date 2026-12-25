//! (Tests only.) What the Gmail in memory answers each request: the API under the account's
//! mailbox, and batches of requests, as Gmail answers them.

use std::cmp::Reverse;

use jiff::SignedDuration;
use ore_mime::part;
use ore_net::{Method, Response};
use serde_json::{Value, json};

use super::finding::finds;
use super::spec::Asked;
use super::{JSON, Kept, Kind, Record, State};
use crate::gmail::labels::{DRAFT, SENT, SPAM, TRASH};
use crate::google::testing::nothing;
use crate::web::testing::Query;

pub(super) const HOST: &str = "https://gmail.googleapis.com";

/// The most requests one batch holds
/// (<https://developers.google.com/workspace/gmail/api/guides/batch>).
const MOST_AT_ONCE: usize = 100;

/// What Gmail answers a request.
#[derive(Clone)]
pub(super) struct Reply {
    pub status: u16,
    /// None for an answer with nothing in it: a 204, or one that has none of the fields asked for.
    json: Option<Value>,
}

impl From<Reply> for Response {
    fn from(reply: Reply) -> Self {
        let Some(json) = reply.json else { return nothing(reply.status) };
        let body = json.to_string().into_bytes();
        Self { status: reply.status, content_type: Some(JSON.to_owned()), retry_after: None, body }
    }
}

fn ok(json: Value) -> Reply {
    Reply { status: 200, json: Some(json) }
}

pub(super) fn refused(status: u16, message: &str) -> Reply {
    Reply { status, json: Some(json!({ "error": { "code": status, "message": message } })) }
}

fn not_found() -> Reply {
    refused(404, "Requested entity was not found.")
}

pub(super) fn answer(
    state: &mut State,
    method: Method,
    url: &str,
    content_type: Option<&str>,
    body: &[u8],
) -> Response {
    let (path, query) = Query::split(url.strip_prefix(HOST).unwrap_or(url));
    if path == "/batch/gmail/v1" {
        return batch(state, content_type.unwrap_or_default(), body);
    }
    let asked = Asked::of(method, url, content_type, body).unwrap_or_else(|why| panic!("{method:?} {url}: {why}"));
    let Some(rest) = path.strip_prefix("/gmail/v1/users/me") else { return refused(404, "No such service.").into() };
    let Reply { status, json } = mailbox(state, method, rest, &query, body);
    let json = if status < 300 { asked.given(json) } else { json };
    Reply { status, json }.into()
}

fn mailbox(state: &mut State, method: Method, path: &str, query: &Query, body: &[u8]) -> Reply {
    let segments: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    match (method, segments.as_slice()) {
        (Method::Get, ["profile"]) => {
            ok(json!({ "emailAddress": "me@gmail.com", "historyId": state.history_id.to_string() }))
        }
        (Method::Get, ["settings", "sendAs"]) => ok(json!({ "sendAs": state.send_as })),
        (Method::Get, ["labels"]) => {
            let labels: Vec<Value> =
                state.labels.iter().map(|(id, name, kind)| json!({ "id": id, "name": name, "type": kind })).collect();
            ok(json!({ "labels": labels }))
        }
        (Method::Get, ["messages"]) => list(state, query),
        (Method::Get, ["messages", id]) if state.fails_on(id) => refused(500, "Backend Error"),
        (Method::Get, ["messages", id]) => {
            state.describe(id, query.get("format").unwrap_or("full")).map_or_else(not_found, ok)
        }
        (Method::Get, ["threads", id]) => thread(state, id, query.get("format").unwrap_or("full")),
        (Method::Post, ["messages", "batchModify"]) => batch_modify(state, body),
        (Method::Post, ["messages", id, "modify"]) => modify(state, id, body),
        (Method::Get, ["history"]) => history(state, query),
        (Method::Get, ["drafts"]) => drafts(state, query),
        (Method::Delete, ["drafts", id]) => match state.drafts.remove(*id) {
            Some(message) => {
                state.delete(&message);
                Reply { status: 204, json: None }
            }
            None => not_found(),
        },
        _ => refused(404, "No such method."),
    }
}

/// Conversation `id`, each of its messages described in `format`, oldest first: those in Spam and
/// Trash too.
fn thread(state: &State, id: &str, format: &str) -> Reply {
    let mut kept: Vec<(&String, &Kept)> = state.messages.iter().filter(|(_, kept)| kept.thread == id).collect();
    if kept.is_empty() {
        return not_found();
    }
    kept.sort_by(|a, b| a.1.received.cmp(&b.1.received).then_with(|| a.0.cmp(b.0)));
    let messages: Vec<Value> = kept.iter().filter_map(|(message, _)| state.describe(message, format)).collect();
    ok(json!({ "id": id, "messages": messages }))
}

/// The messages `query` finds, newest first, a page at a time: under a label when it names one, and
/// in Spam and Trash only when asked.
fn list(state: &State, query: &Query) -> Reply {
    let spam_and_trash = query.get("includeSpamTrash") == Some("true");
    let search = query.get("q").unwrap_or_default();
    if state.refuses_message_ids && search.contains("rfc822msgid:") {
        return refused(400, "Invalid search");
    }
    let label = query.get("labelIds");
    let mut hits: Vec<(&String, &Kept)> = state
        .messages
        .iter()
        .filter(|(_, kept)| spam_and_trash || !kept.labels.iter().any(|label| label == SPAM || label == TRASH))
        .filter(|(_, kept)| label.is_none_or(|label| kept.labels.iter().any(|on| on == label)))
        .filter(|(_, kept)| finds(search, kept))
        .filter(|(id, _)| !state.passed_over.contains(*id))
        .collect();
    hits.sort_by_cached_key(|(id, kept)| (!state.listed_first.contains(*id), Reverse((kept.received, (*id).clone()))));
    let (from, size) = (query.number("pageToken").unwrap_or(0), query.number("maxResults").unwrap_or(100));
    let page: Vec<Value> =
        hits.iter().skip(from).take(size).map(|(id, kept)| json!({ "id": id, "threadId": kept.thread })).collect();
    let mut answer = json!({ "resultSizeEstimate": hits.len() });
    if !page.is_empty() {
        answer["messages"] = json!(page);
    }
    if from + size < hits.len() {
        answer["nextPageToken"] = json!((from + size).to_string());
    }
    ok(answer)
}

fn modify(state: &mut State, id: &str, body: &[u8]) -> Reply {
    let (_, add, remove) = match relabelling(state, body) {
        Ok(asked) => asked,
        Err(refusal) => return refusal,
    };
    if !state.messages.contains_key(id) {
        return not_found();
    }
    state.relabel(id, &add, &remove);
    state.describe(id, "minimal").map_or_else(not_found, ok)
}

/// Changes the labels of every message the request names, as one request. Gmail doesn't say what
/// it answers when it no longer has some of them: this one turns the whole request down as
/// naming what it hasn't, the hardest of what it might answer.
fn batch_modify(state: &mut State, body: &[u8]) -> Reply {
    let (asked, add, remove) = match relabelling(state, body) {
        Ok(asked) => asked,
        Err(refusal) => return refusal,
    };
    let ids: Vec<&str> = asked["ids"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    if ids.iter().any(|id| !state.messages.contains_key(*id)) {
        return not_found();
    }
    for id in ids {
        state.relabel(id, &add, &remove);
    }
    Reply { status: 204, json: None }
}

/// A request to change labels, read: what it asks, and the labels it puts on and takes off. Gmail
/// turns down one naming a label it doesn't list, or Sent or Drafts, where it alone files
/// messages.
fn relabelling(state: &State, body: &[u8]) -> Result<(Value, Vec<String>, Vec<String>), Reply> {
    let asked = serde_json::from_slice::<Value>(body).map_err(|_| refused(400, "Invalid JSON."))?;
    let labels = |key: &str| -> Vec<String> {
        asked[key].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect()
    };
    let (add, remove) = (labels("addLabelIds"), labels("removeLabelIds"));
    if let Some(label) = add
        .iter()
        .chain(&remove)
        .find(|label| *label == SENT || *label == DRAFT || !state.labels.iter().any(|(id, _, _)| id == *label))
    {
        return Err(refused(400, &format!("Invalid label: {label}")));
    }
    Ok((asked, add, remove))
}

fn history(state: &State, query: &Query) -> Reply {
    let start = query.number("startHistoryId").map_or(0, |start| start as u64);
    if start < state.forgotten {
        return if state.takes_forgotten_for_invalid { refused(400, "Invalid startHistoryId") } else { not_found() };
    }
    let records: Vec<&Record> = state
        .history
        .iter()
        .filter(|record| record.id > start && state.shown_to.is_none_or(|shown| record.id <= shown))
        .collect();
    let (from, size) = match query.number("pageToken") {
        None if state.first_page_empty => (0, 0),
        from => (from.unwrap_or(0), query.number("maxResults").unwrap_or(100)),
    };
    let page: Vec<Value> = records.iter().skip(from).take(size).map(|record| written(record)).collect();
    let mut answer = json!({ "historyId": state.history_id.to_string() });
    if !page.is_empty() {
        answer["history"] = json!(page);
    }
    if from + size < records.len() {
        answer["nextPageToken"] = json!((from + size).to_string());
    }
    ok(answer)
}

/// `record` as Gmail writes a history record: of the message, only its names are promised
/// (<https://developers.google.com/workspace/gmail/api/guides/sync>).
fn written(record: &Record) -> Value {
    let message = json!({ "id": record.message, "threadId": record.thread });
    let mut written = json!({
        "id": record.id.to_string(),
        "messages": [{ "id": record.message, "threadId": record.thread }],
    });
    match &record.kind {
        Kind::Added => written["messagesAdded"] = json!([{ "message": message }]),
        Kind::Deleted => written["messagesDeleted"] = json!([{ "message": message }]),
        Kind::LabelsAdded(labels) => written["labelsAdded"] = json!([{ "message": message, "labelIds": labels }]),
        Kind::LabelsRemoved(labels) => written["labelsRemoved"] = json!([{ "message": message, "labelIds": labels }]),
        Kind::Untold => {}
    }
    written
}

/// The drafts, a page at a time: those in Spam and Trash only when asked.
fn drafts(state: &State, query: &Query) -> Reply {
    let spam_and_trash = query.get("includeSpamTrash") == Some("true");
    let listed: Vec<(&String, &String)> = state
        .drafts
        .iter()
        .filter(|(_, message)| !state.passed_over.contains(*message))
        .filter(|(_, message)| {
            spam_and_trash || !state.messages[*message].labels.iter().any(|label| label == SPAM || label == TRASH)
        })
        .collect();
    let (from, size) = (query.number("pageToken").unwrap_or(0), query.number("maxResults").unwrap_or(100));
    let drafts: Vec<Value> = listed
        .iter()
        .skip(from)
        .take(size)
        .map(|&(draft, message)| json!({ "id": draft, "message": { "id": message, "threadId": state.messages[message].thread } }))
        .collect();
    let mut answer = json!({ "resultSizeEstimate": listed.len() });
    if !drafts.is_empty() {
        answer["drafts"] = json!(drafts);
    }
    if from + size < listed.len() {
        answer["nextPageToken"] = json!((from + size).to_string());
    }
    ok(answer)
}

/// Does with `source`, a whole message, what it came to `path` for, as `metadata` says.
pub(super) fn take_in(state: &mut State, path: &str, metadata: &Value, source: Vec<u8>) -> Reply {
    if let Some(message) = state.deleted_before_upload.take() {
        state.delete(&message);
    }
    // No two in the same moment, so that each comes after the last.
    let received = state.now + SignedDuration::from_millis(i64::try_from(state.next).unwrap_or(0));
    let (label, asked) = match path {
        "/messages/send" => (SENT, &metadata["threadId"]),
        "/drafts" => (DRAFT, &metadata["message"]["threadId"]),
        _ => return refused(404, "No such upload."),
    };
    let thread = match asked.as_str() {
        None => state.name("t"),
        Some(thread) if state.threads.contains_key(thread) => thread.to_owned(),
        Some(_) => return not_found(),
    };
    let source = if label == SENT { state.renamed(&source) } else { source };
    let id = state.add(source, vec![label.to_owned()], received, thread);
    let kept = state.describe(&id, "minimal").unwrap_or_default();
    if label == SENT {
        return ok(kept);
    }
    let draft = state.name("r");
    state.drafts.insert(draft.clone(), id);
    ok(json!({ "id": draft, "message": kept }))
}

/// A batch: each part a request, answered by a part holding its answer. Each finds the messages
/// it doesn't change as they were before the batch, the worst of what running them side by side
/// may do.
fn batch(state: &mut State, content_type: &str, body: &[u8]) -> Response {
    let entity = [b"Content-Type: ", content_type.as_bytes(), b"\r\n\r\n", body].concat();
    let root = part::parse(&entity);
    assert!(root.children.len() <= MOST_AT_ONCE, "a batch of {}", root.children.len());
    let mut answers = Vec::new();
    state.before_batch = Some(state.messages.iter().map(|(id, kept)| (id.clone(), kept.labels.clone())).collect());
    for asked in &root.children {
        let text = String::from_utf8_lossy(&asked.body).into_owned();
        let (head, inner_body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
        let mut lines = head.lines();
        let mut request_line = lines.next().unwrap_or_default().split_whitespace();
        let method = match request_line.next() {
            Some("POST") => Method::Post,
            Some("DELETE") => Method::Delete,
            _ => Method::Get,
        };
        let path = request_line.next().unwrap_or_default();
        let inner_type = lines.find_map(|line| line.strip_prefix("Content-Type: "));
        let answer = answer(state, method, &format!("{HOST}{path}"), inner_type, inner_body.as_bytes());
        let id = asked.content_id().unwrap_or_default();
        answers.push(format!(
            "--batch_fake\r\nContent-Type: application/http\r\nContent-ID: <response-{id}>\r\n\r\n\
             HTTP/1.1 {} Answer\r\nContent-Type: {JSON}\r\n\r\n{}\r\n",
            answer.status,
            String::from_utf8_lossy(&answer.body)
        ));
    }
    state.before_batch = None;
    answers.push("--batch_fake--\r\n".to_owned());
    Response {
        status: 200,
        content_type: Some("multipart/mixed; boundary=batch_fake".to_owned()),
        retry_after: None,
        body: answers.concat().into_bytes(),
    }
}
