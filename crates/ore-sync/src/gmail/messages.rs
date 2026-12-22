//! A Gmail message in the store's terms. Gmail describes a message without its bodies: its header
//! fields, its MIME tree with each part's size (its payload), the snippet it shows of it, when it
//! came and the labels it carries. Ore lists it from those as it lists any message before reading
//! it ([`listing`]): the same people, subject and files, under the same part ids, as once it is
//! read whole.

use ore_core::{Header, RemoteRef, ServerError, Timestamp};
use ore_mime::content_id;
use ore_mime::headers::Params;
use ore_mime::layout::{Leaf, Outline};
use ore_mime::{listing, text};
use serde::Deserialize;

use super::api::{Api, MAILBOX, cost, query, read};
use super::batch::Item;
use super::categories;
use super::labels::{self, Labels, Places};

/// How deep a message's MIME tree is read for its list: deeper than mail nests its text and files.
/// A part nested deeper still is read once the message is read whole.
const DEPTH: usize = 6;
/// How many messages a listing of all of them asks for a page: the most Gmail gives at once.
const LISTING: &str = "500";

/// A message as Gmail describes it: as much as the request asked for of it.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Message {
    pub id: String,
    #[serde(default)]
    pub thread_id: Option<String>,
    #[serde(default)]
    pub label_ids: Vec<String>,
    /// The last change in the history that touched it, written as a number in a string.
    #[serde(default)]
    pub history_id: Option<String>,
    #[serde(default)]
    pub snippet: String,
    /// When Gmail took it in, in milliseconds since 1970, written as a number in a string.
    #[serde(default)]
    pub internal_date: Option<String>,
    /// How many bytes Gmail reckons the whole message takes.
    #[serde(default)]
    pub size_estimate: Option<u64>,
    #[serde(default)]
    pub payload: Option<Payload>,
}

/// A page of the messages a query finds, newest first: each by its id and conversation.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Listing {
    #[serde(default)]
    pub messages: Vec<Message>,
    /// What asks for the next page, when there is one.
    #[serde(default)]
    pub next_page_token: Option<String>,
}

/// The page of messages Gmail lists for the query `pairs`.
pub(super) fn list(api: &Api, pairs: &[(&str, &str)]) -> Result<Listing, ServerError> {
    api.get(&format!("/messages{}", query(pairs)), cost::LIST)?
        .ok_or_else(|| ServerError::Garbled("Gmail has no list of messages.".to_owned()))
}

/// The id of every message Gmail has under `label`, or of every one at all for none, Spam and Trash
/// included.
pub(super) fn under(api: &Api, label: Option<&str>) -> Result<Vec<String>, ServerError> {
    let mut ids = Vec::new();
    let mut page_token: Option<String> = None;
    loop {
        let mut pairs = vec![("includeSpamTrash", "true"), ("maxResults", LISTING)];
        pairs.extend(label.map(|label| ("labelIds", label)));
        pairs.extend(page_token.as_deref().map(|token| ("pageToken", token)));
        let listing = list(api, &pairs)?;
        ids.extend(listing.messages.into_iter().map(|listed| listed.id));
        page_token = listing.next_page_token;
        if page_token.is_none() {
            return Ok(ids);
        }
    }
}

/// The messages `ids` names that Gmail has, described as far as Ore lists them, many at a time in
/// batches; and the ids of those it hasn't.
pub(super) fn fetch(api: &Api, ids: &[String]) -> Result<(Vec<Message>, Vec<String>), ServerError> {
    let fields = header_fields();
    let items: Vec<Item> = ids
        .iter()
        .map(|id| {
            let path = format!("{MAILBOX}/messages/{id}{}", query(&[("format", "full"), ("fields", &fields)]));
            Item::get(path, cost::MESSAGE)
        })
        .collect();
    let (mut found, mut missing) = (Vec::new(), Vec::new());
    for (id, answer) in ids.iter().zip(api.batch(&items)?) {
        match answer {
            Some(body) => found.push(read::<Message>(&body)?),
            None => missing.push(id.clone()),
        }
    }
    Ok((found, missing))
}

/// Which of `messages` Gmail still has, in the order named: each asked for by its id alone, many at
/// a time in batches.
pub(super) fn held(api: &Api, messages: &[RemoteRef]) -> Result<Vec<RemoteRef>, ServerError> {
    let items: Vec<Item> = messages
        .iter()
        .map(|message| {
            let path = format!("{MAILBOX}/messages/{message}{}", query(&[("format", "minimal"), ("fields", "id")]));
            Item::get(path, cost::MESSAGE_MINIMAL)
        })
        .collect();
    let answers = api.batch(&items)?;
    Ok(messages.iter().zip(answers).filter_map(|(message, answer)| answer.map(|_| message.clone())).collect())
}

/// One part of a message's MIME tree, without its body.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Payload {
    #[serde(default)]
    pub mime_type: String,
    #[serde(default)]
    pub filename: String,
    #[serde(default)]
    pub headers: Vec<Field>,
    #[serde(default)]
    pub body: Body,
    #[serde(default)]
    pub parts: Vec<Payload>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub(super) struct Field {
    pub name: String,
    pub value: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub(super) struct Body {
    /// The part's size decoded, in bytes.
    #[serde(default)]
    pub size: usize,
}

impl Payload {
    fn field(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|field| field.name.eq_ignore_ascii_case(name)).map(|field| field.value.as_str())
    }
}

/// What a request for a message asks Gmail for to list it (its `fields`): everything but the
/// bodies of its parts, read [`DEPTH`] deep.
pub(super) fn header_fields() -> String {
    let mut part = "mimeType,filename,headers,body/size".to_owned();
    for _ in 0..DEPTH {
        part = format!("mimeType,filename,headers,body/size,parts({part})");
    }
    format!("id,threadId,labelIds,historyId,snippet,internalDate,sizeEstimate,payload({part})")
}

/// The headers Ore lists `messages` by, in the same order, filed under those of `labels` that are
/// places.
pub(super) fn headers<'a, I>(messages: I, labels: &mut Labels) -> Result<Vec<Header>, ServerError>
where
    I: IntoIterator<Item = &'a Message, IntoIter: Clone>,
{
    let messages = messages.into_iter();
    let places = labels.placing(messages.clone().flat_map(|message| &message.label_ids))?;
    messages.map(|message| header(message, places)).collect()
}

/// The header Ore lists `message` by, filed under the labels that are `places`.
fn header(message: &Message, places: &Places) -> Result<Header, ServerError> {
    let received = message
        .internal_date
        .as_deref()
        .and_then(|millis| millis.parse::<i64>().ok())
        .and_then(|millis| Timestamp::from_millisecond(millis).ok())
        .ok_or_else(|| ServerError::Garbled(format!("Gmail said nothing of when message {} came.", message.id)))?;
    let payload = message.payload.clone().unwrap_or_default();
    let fields: String = payload
        .headers
        .iter()
        .map(|field| format!("{}: {}\r\n", field.name, field.value.replace(['\r', '\n'], " ")))
        .collect();
    // Gmail's snippet is HTML-escaped text.
    let preview = text::snippet(&text::decode_entities(&message.snippet), text::PREVIEW_LEN);
    let mut header =
        listing::listed(fields.as_bytes(), &node(&payload, ""), preview, RemoteRef::new(message.id.as_str()), received);
    header.mailboxes = places.filed(&message.label_ids);
    header.flags = labels::flags(&message.label_ids);
    // Gmail sorts mail itself: its word stands in place of Ore's guess.
    header.category = categories::of(&message.label_ids);
    header.thread_hint = message.thread_id.clone();
    header.size = message.size_estimate;
    Ok(header)
}

/// `payload`, the part `id` names, as ore-mime outlines a message: parts numbered as IMAP numbers
/// them, the root of a message of one part being "1". Only a multipart holds parts: a message
/// attached whole is a file.
fn node(payload: &Payload, id: &str) -> Outline {
    let content_type = payload.field("Content-Type").map(Params::parse);
    let mime_type = payload.mime_type.to_ascii_lowercase();
    let Some(subtype) = mime_type.strip_prefix("multipart/") else {
        return Outline::Leaf(leaf(payload, if id.is_empty() { "1" } else { id }, content_type.as_ref()));
    };
    Outline::Multipart {
        subtype: subtype.to_owned(),
        start: content_type.as_ref().and_then(|params| params.get("start")).map(str::to_owned),
        parts: payload
            .parts
            .iter()
            .enumerate()
            .map(|(index, part)| {
                let child = if id.is_empty() { (index + 1).to_string() } else { format!("{id}.{}", index + 1) };
                node(part, &child)
            })
            .collect(),
    }
}

fn leaf(payload: &Payload, part_id: &str, content_type: Option<&Params>) -> Leaf {
    let disposition = payload.field("Content-Disposition").map(Params::parse);
    let filename = Some(payload.filename.as_str())
        .filter(|name| !name.is_empty())
        .or_else(|| disposition.as_ref().and_then(|d| d.get("filename")))
        .or_else(|| content_type.and_then(|t| t.get("name")));
    let content_id = payload.field("Content-ID").map(content_id::bare);
    let disposition = disposition.as_ref().map(|d| d.value.as_str());
    Leaf::new(part_id, &payload.mime_type, disposition, filename, content_id, payload.body.size)
}

#[cfg(test)]
mod tests;
