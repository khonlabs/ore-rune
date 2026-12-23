//! (Tests only.) What the Outlook in memory answers each request: folders, messages and their
//! changes, drafts and mail made from RFC 5322 source, files added to messages and upload sessions,
//! and batches of requests, answered out of order, as Graph answers them. A request carries at
//! most 4 MiB, and a batch at most 20 requests.

use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ore_core::Timestamp;
use ore_mime::message::HeaderSummary;
use ore_net::{Method, Request, Response};
use percent_encoding::{NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use serde_json::{Value, json};

use super::describing::Asked;
use super::{DUMPSTER, Dropped, File, JSON, Kept, Sent, State, UPLOADS, Upload, failing, listing};
use crate::graph::api::ROOT;

/// The most bytes a request carries.
const MOST_REQUEST: usize = 4 * 1024 * 1024;
/// What an upload session's pieces are a multiple of, all but the last.
const PIECE: usize = 320 * 1024;
/// The fewest bytes a file has for an upload session to take it.
const LEAST_UPLOAD: u64 = 3 * 1024 * 1024;

/// What Graph answers a request.
pub(super) struct Reply {
    status: u16,
    body: Vec<u8>,
}

pub(super) fn ok(json: Value) -> Reply {
    Reply { status: 200, body: json.to_string().into_bytes() }
}

fn made(json: Value) -> Reply {
    Reply { status: 201, body: json.to_string().into_bytes() }
}

/// Taken in, with nothing to say (`202 Accepted`).
fn accepted() -> Reply {
    Reply { status: 202, body: Vec::new() }
}

fn done() -> Reply {
    Reply { status: 204, body: Vec::new() }
}

pub(super) fn refused(status: u16, code: &str, message: &str) -> Reply {
    Reply { status, body: json!({ "error": { "code": code, "message": message } }).to_string().into_bytes() }
}

pub(super) fn not_found() -> Reply {
    refused(404, "ErrorItemNotFound", "The specified object was not found in the store.")
}

fn respond(reply: Reply) -> Response {
    Response { status: reply.status, content_type: Some(JSON.to_owned()), retry_after: None, body: reply.body }
}

/// A request's query, its values decoded, in the order written.
#[derive(Default)]
pub(super) struct Query(Vec<(String, String)>);

impl Query {
    fn parse(query: &str) -> Self {
        Self(
            query
                .split('&')
                .filter(|pair| !pair.is_empty())
                .map(|pair| {
                    let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
                    (decode(name), decode(value))
                })
                .collect(),
        )
    }

    /// A query that selects `fields`.
    pub fn selecting(fields: &str) -> Self {
        Self(vec![("$select".to_owned(), fields.to_owned())])
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.0.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str())
    }

    pub fn number(&self, name: &str) -> Option<usize> {
        self.get(name).and_then(|value| value.parse().ok())
    }

    /// The query written again, `name` set to `value`.
    pub fn with(&self, name: &str, value: &str) -> String {
        let pairs = self.0.iter().filter(|(key, _)| key != name).map(|(key, value)| (key.as_str(), value.as_str()));
        pairs
            .chain([(name, value)])
            .map(|(key, value)| format!("{}={}", encode(key), encode(value)))
            .collect::<Vec<_>>()
            .join("&")
    }
}

fn decode(text: &str) -> String {
    percent_decode_str(text).decode_utf8_lossy().into_owned()
}

fn encode(text: &str) -> String {
    utf8_percent_encode(text, NON_ALPHANUMERIC).to_string()
}

fn header<'r>(request: &'r Request, name: &str) -> Option<&'r str> {
    request.headers.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str())
}

pub(super) fn answer(state: &mut State, request: &Request) -> Response {
    if request.body.len() > MOST_REQUEST {
        return respond(refused(413, "RequestEntityTooLarge", "The request is larger than Graph takes."));
    }
    let path = request.url.strip_prefix(ROOT).unwrap_or(&request.url);
    let (path, query) = path.split_once('?').unwrap_or((path, ""));
    if path == "/$batch" {
        return respond(batch(state, &request.body));
    }
    let query = Query::parse(query);
    let page = header(request, "Prefer")
        .and_then(|prefer| prefer.split(',').find_map(|part| part.trim().strip_prefix("odata.maxpagesize=")))
        .and_then(|size| size.parse().ok());
    respond(route(state, request, path, &query, page))
}

fn route(state: &mut State, request: &Request, path: &str, query: &Query, page: Option<usize>) -> Reply {
    let segments: Vec<String> = path.trim_start_matches('/').split('/').map(decode).collect();
    let segments: Vec<&str> = segments.iter().map(String::as_str).collect();
    let body = &request.body;
    match (request.method, segments.as_slice()) {
        (Method::Get, ["me", "mailFolders"]) => children(state, "f-msgfolderroot", path, query),
        (Method::Get, ["me", "mailFolders", folder]) => match state.folder_id(folder) {
            Some(id) => ok(state.describe_folder(state.folders.iter().find(|folder| folder.id == id).unwrap())),
            None => not_found(),
        },
        (Method::Get, ["me", "mailFolders", folder, "childFolders"]) => match state.folder_id(folder) {
            Some(id) => children(state, &id, path, query),
            None => not_found(),
        },
        (Method::Get, ["me", "mailFolders", folder, "messages"]) => listing::list(state, Some(folder), path, query),
        (Method::Get, ["me", "mailFolders", folder, "messages", "delta"]) => listing::delta(state, folder, query, page),
        (Method::Post, ["me", "mailFolders", folder, "messages"]) => {
            make(state, folder, header(request, "Content-Type"), body)
        }
        (Method::Get, ["me", "messages"]) => listing::list(state, None, path, query),
        (Method::Get, ["me", "messages", id]) => state.describe(id, &Asked::by(query)).map_or_else(not_found, ok),
        (Method::Get, ["me", "messages", id, "$value"]) => match state.messages.get(*id) {
            Some(kept) => Reply { status: 200, body: kept.source.clone() },
            None => not_found(),
        },
        (Method::Patch, ["me", "messages", id]) => flag(state, id, body),
        (Method::Delete, ["me", "messages", id]) => delete(state, id),
        (Method::Post, ["me", "messages", id, "permanentDelete"]) => {
            if state.purge(id) {
                done()
            } else {
                not_found()
            }
        }
        (Method::Post, ["me", "messages", id, "move"]) => move_to(state, id, body),
        (Method::Post, ["me", "messages", id, "send"]) => send_draft(state, id),
        (Method::Get, ["me", "messages", id, "attachments"]) => attached(state, id),
        (Method::Post, ["me", "messages", id, "attachments"]) => attach(state, id, body),
        (Method::Post, ["me", "messages", id, "attachments", "createUploadSession"]) => open_upload(state, id, body),
        (Method::Post, ["me", "sendMail"]) => send_mail(state, header(request, "Content-Type"), body),
        _ => refused(400, "BadRequest", "Unsupported segment type."),
    }
}

/// The folders in `parent` a listing names, a page of `$top` at a time.
fn children(state: &State, parent: &str, path: &str, query: &Query) -> Reply {
    let children = state.folders.iter().filter(|folder| folder.parent.as_deref() == Some(parent) && !folder.hidden);
    let folders: Vec<Value> = children.map(|folder| state.describe_folder(folder)).collect();
    let (skip, top) = (query.number("$skip").unwrap_or(0), query.number("$top").unwrap_or(listing::PAGE));
    let mut answer = json!({ "value": folders.iter().skip(skip).take(top).collect::<Vec<_>>() });
    if skip + top < folders.len() {
        answer["@odata.nextLink"] = json!(format!("{ROOT}{path}?{}", query.with("$skip", &(skip + top).to_string())));
    }
    ok(answer)
}

/// `body` as JSON, or the refusal of a body that isn't.
fn json_of(body: &[u8]) -> Result<Value, Reply> {
    serde_json::from_slice(body).map_err(|_| refused(400, "BadRequest", "Unable to read JSON request payload."))
}

/// RFC 5322 source sent base64-encoded as `text/plain`, as Graph takes MIME.
fn mime(content_type: Option<&str>, body: &[u8]) -> Result<Vec<u8>, Reply> {
    if content_type != Some("text/plain") {
        return Err(refused(415, "UnsupportedMediaType", "MIME content is sent as text/plain."));
    }
    STANDARD.decode(body).map_err(|_| refused(400, "ErrorMimeContentInvalidBase64String", "Invalid base64 string."))
}

/// When a message made from `source` came: the date it says.
fn dated(source: &[u8]) -> Timestamp {
    HeaderSummary::of_message(source).date.unwrap_or(Timestamp::UNIX_EPOCH)
}

fn make(state: &mut State, folder: &str, content_type: Option<&str>, body: &[u8]) -> Reply {
    let source = match mime(content_type, body) {
        Ok(source) => source,
        Err(refusal) => return refusal,
    };
    let Some(folder) = state.folder_id(folder) else { return not_found() };
    let received = dated(&source);
    let source =
        if state.drops.contains(&Dropped::MessageId) { renamed(&source, state.messages.len()) } else { source };
    let names_draft = !state.drops.contains(&Dropped::DraftId);
    let kept = Kept { draft: true, names_draft, ..own(folder, source, received) };
    let id = state.add(kept);
    made(state.describe(&id, &Asked::whole()).unwrap())
}

/// `source` with a Message-ID of Exchange's own, its `count`th.
fn renamed(source: &[u8], count: usize) -> Vec<u8> {
    let given = format!("<{}>", HeaderSummary::of_message(source).message_id.unwrap());
    String::from_utf8_lossy(source).replacen(&given, &format!("<DB9P{count}@outlook.example>"), 1).into_bytes()
}

/// A message of the account's own, made from `source`, in `folder`: read.
fn own(folder: String, source: Vec<u8>, received: Timestamp) -> Kept {
    Kept {
        folder,
        source,
        received,
        read: true,
        flagged: false,
        draft: false,
        verb: None,
        icon: None,
        names_draft: true,
        files: Vec::new(),
    }
}

/// Deletes message `id`, as from Deleted Items: one deleted already isn't there to be.
fn delete(state: &mut State, id: &str) -> Reply {
    let dumpster = format!("f-{DUMPSTER}");
    if state.messages.get(id).is_some_and(|kept| kept.folder == dumpster) {
        return refused(403, "ErrorCannotDeleteObject", "Object cannot be deleted.");
    }
    if state.file(id, &dumpster) { done() } else { not_found() }
}

fn flag(state: &mut State, id: &str, body: &[u8]) -> Reply {
    let asked = match json_of(body) {
        Ok(asked) => asked,
        Err(refusal) => return refusal,
    };
    let read = asked["isRead"].as_bool();
    let flagged = asked["flag"]["flagStatus"].as_str().map(|status| status == "flagged");
    let properties = asked["singleValueExtendedProperties"].as_array();
    let property = |id: &str| {
        let asked = properties?.iter().find(|property| property["id"] == id)?;
        asked["value"].as_str()?.parse::<i64>().ok()
    };
    let (verb, icon) = (property("Integer 0x1081"), property("Integer 0x1080"));
    let is_draft = state.messages.get(id).is_some_and(|kept| kept.draft);
    if properties.is_some() && state.only_drafts_properties && !is_draft {
        return refused(400, "ErrorInvalidPropertySet", "The property can only be set on a draft.");
    }
    let changes = [("isRead", read.is_some()), ("flag", flagged.is_some()), ("properties", properties.is_some())];
    let fields: Vec<&'static str> = changes.iter().filter(|(_, asked)| *asked).map(|(field, _)| *field).collect();
    let changed = state.change(id, &fields, |kept| {
        kept.read = read.unwrap_or(kept.read);
        kept.flagged = flagged.unwrap_or(kept.flagged);
        kept.verb = verb.or(kept.verb);
        kept.icon = icon.or(kept.icon);
    });
    if changed { ok(state.describe(id, &Asked::whole()).unwrap()) } else { not_found() }
}

/// Moves message `id`. A folder gone answers in the same words a message gone does.
fn move_to(state: &mut State, id: &str, body: &[u8]) -> Reply {
    let asked = match json_of(body) {
        Ok(asked) => asked,
        Err(refusal) => return refusal,
    };
    let Some(folder) = asked["destinationId"].as_str() else {
        return refused(400, "ErrorInvalidIdMalformed", "Id is malformed.");
    };
    let Some(folder) = state.folder_id(folder) else { return not_found() };
    if state.file(id, &folder) { made(state.describe(id, &Asked::whole()).unwrap()) } else { not_found() }
}

/// Sends the draft `id`, the files added to it with it, and files it in Sent Items.
fn send_draft(state: &mut State, id: &str) -> Reply {
    let Some(kept) = state.messages.get(id) else { return not_found() };
    if !kept.draft {
        return refused(400, "ErrorInvalidRequest", "Only drafts can be sent.");
    }
    state.sent.push(Sent { source: kept.source.clone(), files: kept.files.clone() });
    state.file(id, "f-sentitems");
    state.change(id, &["isDraft"], |kept| kept.draft = false);
    accepted()
}

/// Sends the message whose source `body` carries, and files a copy in Sent Items.
fn send_mail(state: &mut State, content_type: Option<&str>, body: &[u8]) -> Reply {
    let source = match mime(content_type, body) {
        Ok(source) => source,
        Err(refusal) => return refusal,
    };
    state.sent.push(Sent { source: source.clone(), files: Vec::new() });
    let received = dated(&source);
    state.add(own("f-sentitems".to_owned(), source, received));
    accepted()
}

/// The files added to message `id`, those its source carries left out.
fn attached(state: &State, id: &str) -> Reply {
    let Some(kept) = state.messages.get(id) else { return not_found() };
    let files = kept.files.iter().map(|file| json!({ "name": file.name, "size": file.data.len() }));
    ok(json!({ "value": files.collect::<Vec<_>>() }))
}

fn attach(state: &mut State, id: &str, body: &[u8]) -> Reply {
    let asked = match json_of(body) {
        Ok(asked) => asked,
        Err(refusal) => return refusal,
    };
    if asked["@odata.type"] != "#microsoft.graph.fileAttachment" {
        return refused(400, "ErrorInvalidRequest", "Only file attachments are taken.");
    }
    let Some(data) = asked["contentBytes"].as_str().and_then(|bytes| STANDARD.decode(bytes).ok()) else {
        return refused(400, "ErrorInvalidRequest", "No content bytes.");
    };
    let file = described(&asked, data);
    let name = file.name.clone();
    if state.change(id, &["hasAttachments"], |kept| kept.files.push(file)) {
        made(json!({ "id": "a1", "name": name }))
    } else {
        not_found()
    }
}

/// The file `asked` describes, holding `data`: a file attachment and an upload's item name its
/// fields alike.
fn described(asked: &Value, data: Vec<u8>) -> File {
    let text = |field: &str| asked[field].as_str().map(str::to_owned);
    File {
        name: text("name").unwrap_or_default(),
        content_type: text("contentType").unwrap_or_default(),
        shown_as: text("contentId").filter(|_| asked["isInline"] == true),
        data,
    }
}

fn open_upload(state: &mut State, id: &str, body: &[u8]) -> Reply {
    let asked = match json_of(body) {
        Ok(asked) => asked,
        Err(refusal) => return refusal,
    };
    let item = &asked["AttachmentItem"];
    if !state.messages.contains_key(id) {
        return not_found();
    }
    if item["attachmentType"] != "file" {
        return refused(400, "ErrorInvalidRequest", "Only files are uploaded.");
    }
    if item["size"].as_u64().is_none_or(|size| size < LEAST_UPLOAD) {
        let code = "ErrorAttachmentSizeShouldNotBeLessThanMinimumSize";
        return refused(400, code, "The attachment size must be greater than the minimum size.");
    }
    let upload = Upload {
        message: id.to_owned(),
        file: described(item, Vec::new()),
        size: item["size"].as_u64().unwrap_or_default() as usize,
    };
    let session = state.name("u");
    state.uploads.insert(session.clone(), upload);
    made(json!({ "uploadUrl": format!("{UPLOADS}{session}?authtoken=t"), "nextExpectedRanges": ["0-"] }))
}

/// What an upload session answers a piece of its file, or a question of how far it has come. One that
/// carries the account's token is turned down, as Outlook turns it down; so is a piece that doesn't
/// go on from where the file stands, as one it already has.
pub(super) fn upload(state: &mut State, request: &Request, authorized: bool) -> Response {
    if authorized {
        return respond(refused(401, "InvalidAuthenticationToken", "Upload sessions carry their own token."));
    }
    let session = request.url.strip_prefix(UPLOADS).and_then(|rest| rest.split('?').next()).unwrap_or_default();
    let Some(upload) = state.uploads.get_mut(session) else { return respond(not_found()) };
    if request.method == Method::Get {
        return respond(ok(json!({ "nextExpectedRanges": [format!("{}-", upload.file.data.len())] })));
    }
    let range = header(request, "Content-Range").and_then(|range| range.strip_prefix("bytes ")).and_then(|range| {
        let (span, size) = range.split_once('/')?;
        let (first, last) = span.split_once('-')?;
        Some((first.parse::<usize>().ok()?, last.parse::<usize>().ok()?, size.parse::<usize>().ok()?))
    });
    let piece = request.body.len();
    let Some((first, _, _)) = range.filter(|&(first, last, size)| {
        request.method == Method::Put
            && last + 1 - first == piece
            && size == upload.size
            && piece <= MOST_REQUEST
            && (piece.is_multiple_of(PIECE) || last + 1 == size)
    }) else {
        return respond(refused(400, "InvalidRange", "The range isn't one of the file's."));
    };
    if first != upload.file.data.len() {
        return respond(refused(416, "InvalidRange", "The range doesn't follow on."));
    }
    upload.file.data.extend_from_slice(&request.body);
    if upload.file.data.len() < upload.size {
        return respond(ok(json!({ "nextExpectedRanges": [upload.file.data.len().to_string()] })));
    }
    let upload = state.uploads.remove(session).unwrap();
    state.change(&upload.message, &["hasAttachments"], |kept| kept.files.push(upload.file));
    respond(Reply { status: 201, body: Vec::new() })
}

/// The answers to a batch's requests, in reverse order, as Graph answers in whatever order it got
/// to them; those past as many as it runs at once turned away.
fn batch(state: &mut State, body: &[u8]) -> Reply {
    let asked = match json_of(body) {
        Ok(asked) => asked,
        Err(refusal) => return refusal,
    };
    let requests = asked["requests"].as_array().cloned().unwrap_or_default();
    if requests.len() > 20 {
        return refused(400, "BadRequest", "A batch holds at most 20 requests.");
    }
    let mut responses = Vec::new();
    for (place, item) in requests.iter().enumerate() {
        let Some(request) = item_of(item) else { return refused(400, "BadRequest", "Unknown method.") };
        let answer = if state.at_once.is_some_and(|at_once| place >= at_once) {
            let reason = "Application is over its MailboxConcurrency limit.";
            Response {
                retry_after: Some(Duration::from_secs(1)),
                ..respond(refused(429, "ApplicationThrottled", reason))
            }
        } else {
            answer_item(state, &request)
        };
        let mut headers = json!({ "Content-Type": JSON });
        if let Some(retry_after) = answer.retry_after {
            headers["Retry-After"] = json!(retry_after.as_secs().to_string());
        }
        let mut response = json!({ "id": item["id"], "status": answer.status, "headers": headers });
        if let Ok(body) = serde_json::from_slice::<Value>(&answer.body) {
            response["body"] = body;
        }
        responses.push(response);
    }
    responses.reverse();
    ok(json!({ "responses": responses }))
}

/// What a request within a batch is answered: what fails it, or what it would be on its own.
fn answer_item(state: &mut State, request: &Request) -> Response {
    match failing::meet(&mut state.failures, request, true) {
        Some(met) => {
            if met.done {
                answer(state, request);
            }
            met.answer.unwrap_or_else(|_| respond(refused(504, "GatewayTimeout", "Outlook didn't answer in time.")))
        }
        None => answer(state, request),
    }
}

/// The request `item` of a batch is.
fn item_of(item: &Value) -> Option<Request> {
    let method = match item["method"].as_str()? {
        "GET" => Method::Get,
        "POST" => Method::Post,
        "PATCH" => Method::Patch,
        "PUT" => Method::Put,
        "DELETE" => Method::Delete,
        _ => return None,
    };
    let request = Request::new(method, format!("{ROOT}{}", item["url"].as_str().unwrap_or_default()));
    Some(match item.get("body") {
        Some(body) => request.body("application/json", body.to_string()),
        None => request,
    })
}

/// The method and path of `request`, without its query, or those of each request of a batch.
pub(super) fn paths(request: &Request) -> Vec<String> {
    let written = |request: &Request| {
        let path = request.url.strip_prefix(ROOT).unwrap_or(&request.url);
        format!("{:?} {}", request.method, path.split('?').next().unwrap_or_default())
    };
    if !request.url.ends_with("/$batch") {
        return vec![written(request)];
    }
    let batch: Value = serde_json::from_slice(&request.body).unwrap();
    batch["requests"].as_array().unwrap().iter().filter_map(item_of).map(|item| written(&item)).collect()
}
