//! A Gmail message in the store's terms. Gmail describes a message without its bodies: its header
//! fields, its MIME tree with each part's size (its payload), the snippet it shows of it, when it
//! came and the labels it carries. Ore lists it from those as it lists any message before reading
//! it ([`listing`]): the same people, subject and files, under the same part ids, as once it is
//! read whole.

use std::collections::HashSet;
use std::iter;

use ore_core::{Attachments, Header, RemoteMailboxId, RemoteRef, ServerError, Timestamp};
use ore_mime::content_id;
use ore_mime::headers::Params;
use ore_mime::layout::{Leaf, Outline};
use ore_mime::part::sent_filename;
use ore_mime::{listing, text};
use serde::Deserialize;

use super::api::{Api, MAILBOX, cost, query, read};
use super::categories;
use super::labels::{self, CHAT, Labels, Places, SENT};
use crate::google::batch::Item;

/// How deep a message's MIME tree is read for its list: deeper than mail nests its text and files.
/// A part nested deeper still is read once the message is read whole.
const DEPTH: usize = 6;
/// How many messages a page of a listing holds: the most Gmail gives at once, for what a page of any
/// size takes of the quota.
pub(super) const LISTING: &str = "500";
/// What is asked of a listing read for its ids. How many messages it reckons there are is never read:
/// it is in every answer, and Google answers nothing at all that has none of what was asked for.
const IDS: &str = "messages/id,nextPageToken,resultSizeEstimate";
/// How many messages asked for at once and all failed on are Gmail failing, and not the messages.
const MANY: usize = 5;

/// A message as Gmail describes it: as much as the request asked for of it.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Message {
    pub id: String,
    #[serde(default)]
    pub thread_id: Option<String>,
    #[serde(default)]
    pub label_ids: Vec<String>,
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

impl Message {
    /// Whether it carries `label`.
    pub fn carries(&self, label: &str) -> bool {
        self.label_ids.iter().any(|carried| carried == label)
    }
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

/// The page of messages Gmail lists for the query `pairs`, each by its id alone.
pub(super) fn list_ids(api: &Api, pairs: &[(&str, &str)]) -> Result<Listing, ServerError> {
    list(api, &[pairs, &[("fields", IDS)]].concat())
}

/// The id of every message Gmail has under `label`, newest first, Spam and Trash included.
pub(super) fn under(api: &Api, label: &str) -> Result<Vec<String>, ServerError> {
    every(api, &[("labelIds", label)])
}

/// The id of every message there is, newest first, Spam and Trash included: all of the account's
/// mail.
pub(super) fn mail(api: &Api) -> Result<Vec<String>, ServerError> {
    let mut mail = every(api, &[])?;
    let chats = chats(api, None)?;
    mail.retain(|id| !chats.contains(id));
    Ok(mail)
}

/// The ids of the chats Gmail lists among the account's mail, those the query `words` finds.
pub(super) fn chats(api: &Api, words: Option<&str>) -> Result<HashSet<String>, ServerError> {
    let picks: Vec<_> = iter::once(("labelIds", CHAT)).chain(words.map(|words| ("q", words))).collect();
    Ok(every(api, &picks)?.into_iter().collect())
}

/// The id of every message Gmail has that came at `second` since 1970 or after, newest first, Spam
/// and Trash included.
pub(super) fn since(api: &Api, second: i64) -> Result<Vec<String>, ServerError> {
    every(api, &[("q", &format!("after:{second}"))])
}

/// The id of every message in Sent that went at `second` since 1970 or after, newest first.
pub(super) fn sent_since(api: &Api, second: i64) -> Result<Vec<String>, ServerError> {
    every(api, &[("labelIds", SENT), ("q", &format!("after:{second}"))])
}

/// The ids of the messages the query `words` finds that carry files, under `label` where there is one.
fn with_files(api: &Api, label: Option<&RemoteMailboxId>, words: &str) -> Result<HashSet<String>, ServerError> {
    let words = format!("has:attachment {words}");
    let picks: Vec<_> = label.map(|label| ("labelIds", label.as_str())).into_iter().chain([("q", &*words)]).collect();
    Ok(every(api, &picks)?.into_iter().collect())
}

/// The id of every message the query `picks`, page after page.
fn every(api: &Api, picks: &[(&str, &str)]) -> Result<Vec<String>, ServerError> {
    let mut ids = Vec::new();
    let mut page_token: Option<String> = None;
    loop {
        let mut pairs = vec![("includeSpamTrash", "true"), ("maxResults", LISTING)];
        pairs.extend(picks);
        pairs.extend(page_token.as_deref().map(|token| ("pageToken", token)));
        let listing = list_ids(api, &pairs)?;
        ids.extend(listing.messages.into_iter().map(|listed| listed.id));
        page_token = listing.next_page_token;
        if page_token.is_none() {
            return Ok(ids);
        }
    }
}

/// What Gmail says of the messages asked for by their ids.
#[derive(Debug, Default)]
pub(super) struct Listed {
    /// The headers Ore lists those it has by, in the order asked.
    pub headers: Vec<Header>,
    /// The ids of those it hasn't, a chat among them: it is no mail.
    pub missing: Vec<String>,
    /// The ids of those it has and failed to describe, each with why. One message it can't describe
    /// is no reason to leave the others unread.
    pub failed: Vec<(String, ServerError)>,
}

impl Listed {
    /// What was listed, unless every one of many failed: that is Gmail failing, to be asked later.
    fn or_failed(self) -> Result<Self, ServerError> {
        let answered = !self.headers.is_empty() || !self.missing.is_empty();
        match self.failed.first() {
            Some((_, why)) if !answered && self.failed.len() >= MANY => Err(why.clone()),
            _ => Ok(self),
        }
    }
}

/// The messages `ids` names as Ore lists them, filed under those of `labels` that are places. Fails
/// when Gmail fails on every one of many.
pub(super) fn listed(api: &Api, labels: &mut Labels, ids: &[String]) -> Result<Listed, ServerError> {
    listed_alone(api, labels, ids)?.or_failed()
}

/// [`listed`], for messages Gmail failed on before: that it fails on them all again says nothing of
/// Gmail.
pub(super) fn listed_alone(api: &Api, labels: &mut Labels, ids: &[String]) -> Result<Listed, ServerError> {
    described(api, labels, ids, Telling::Parts)
}

/// [`listed`] by their header fields alone, for a third of the quota: which files each carries isn't
/// said, only listed once it is read whole. Whether it carries any is asked of all of them at once, by
/// the span of time they came in, and the `label` they are all under where there is one: the few of a
/// quiet label may span years of the account's mail.
pub(super) fn listed_in_brief(
    api: &Api,
    labels: &mut Labels,
    ids: &[String],
    label: Option<&RemoteMailboxId>,
) -> Result<Listed, ServerError> {
    let mut listed = described(api, labels, ids, Telling::Fields)?.or_failed()?;
    let seconds = || listed.headers.iter().map(|header| header.received.as_second());
    let (Some(first), Some(last)) = (seconds().min(), seconds().max()) else { return Ok(listed) };
    let with_files = with_files(api, label, &format!("after:{} before:{}", first - 1, last + 1))?;
    for header in &mut listed.headers {
        header.attachments = Attachments::Unlisted { files: with_files.contains(header.reference.as_str()) };
    }
    Ok(listed)
}

/// How much Gmail tells of each message to be listed.
#[derive(Clone, Copy)]
enum Telling {
    /// Its header fields.
    Fields,
    /// Its MIME tree too, which names its files.
    Parts,
}

impl Telling {
    fn item(self, id: &str) -> Item {
        let (format, fields, units) = match self {
            Self::Fields => ("metadata", listing_fields("mimeType,headers"), cost::MESSAGE_MINIMAL),
            Self::Parts => ("full", header_fields(), cost::MESSAGE),
        };
        Item::get(format!("{MAILBOX}/messages/{id}{}", query(&[("format", format), ("fields", &fields)])), units)
    }
}

fn described(api: &Api, labels: &mut Labels, ids: &[String], telling: Telling) -> Result<Listed, ServerError> {
    if ids.is_empty() {
        return Ok(Listed::default());
    }
    let items: Vec<Item> = ids.iter().map(|id| telling.item(id)).collect();
    let (mut found, mut listed) = (Vec::new(), Listed::default());
    for (id, answer) in ids.iter().zip(api.batch(&items)?) {
        match answer.and_then(|body| body.as_deref().map(read::<Message>).transpose()) {
            Ok(Some(message)) if !message.carries(CHAT) => found.push(message),
            Ok(_) => listed.missing.push(id.clone()),
            Err(why) => listed.failed.push((id.clone(), why)),
        }
    }
    let (headers, unreadable) = headers(&found, labels)?;
    listed.headers = headers;
    listed.failed.extend(unreadable);
    Ok(listed)
}

/// Which of `messages` Gmail still has, in the order named. Fails when it can't say of one.
pub(super) fn held(api: &Api, messages: &[RemoteRef]) -> Result<Vec<RemoteRef>, ServerError> {
    let there = standing(api, messages)?.into_iter().zip(messages);
    Ok(there.filter_map(|(there, message)| there.map(|_| message.clone())).collect())
}

/// Each of `messages` as it stands now, by its labels; none for one Gmail hasn't. Each is asked for by
/// its id alone, many at a time in batches. Fails when Gmail can't say of one.
pub(super) fn standing(api: &Api, messages: &[RemoteRef]) -> Result<Vec<Option<Message>>, ServerError> {
    let items: Vec<Item> = messages
        .iter()
        .map(|message| {
            let fields = query(&[("format", "minimal"), ("fields", "id,labelIds")]);
            Item::get(format!("{MAILBOX}/messages/{message}{fields}"), cost::MESSAGE_MINIMAL)
        })
        .collect();
    let answers = api.batch(&items)?;
    answers.into_iter().map(|answer| answer?.as_deref().map(read).transpose()).collect()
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
    #[serde(default)]
    pub name: String,
    /// Left out where it's empty, as Google leaves out all that is.
    #[serde(default)]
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
    listing_fields(&part)
}

/// The same, with `payload` of the message's MIME tree.
fn listing_fields(payload: &str) -> String {
    format!("id,threadId,labelIds,snippet,internalDate,sizeEstimate,payload({payload})")
}

/// The headers Ore lists `messages` by, in the same order, filed under those of `labels` that are
/// places; and the id of each it can't list, with why.
pub(super) fn headers<'a, I>(messages: I, labels: &mut Labels) -> Result<(Vec<Header>, Unlisted), ServerError>
where
    I: IntoIterator<Item = &'a Message, IntoIter: Clone>,
{
    let messages = messages.into_iter();
    let places = labels.placing(messages.clone().flat_map(|message| &message.label_ids))?;
    let (mut headers, mut unlisted) = (Vec::new(), Unlisted::new());
    for message in messages {
        match header(message, places) {
            Ok(header) => headers.push(header),
            Err(why) => unlisted.push((message.id.clone(), why)),
        }
    }
    Ok((headers, unlisted))
}

/// Messages Gmail described in a way Ore can't list, by their ids, each with what was wrong.
type Unlisted = Vec<(String, ServerError)>;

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
    let content_type = payload.field("Content-Type").map(Params::parse).unwrap_or_default();
    let mime_type = payload.mime_type.to_ascii_lowercase();
    let Some(subtype) = mime_type.strip_prefix("multipart/") else {
        return Outline::Leaf(leaf(payload, if id.is_empty() { "1" } else { id }, &content_type));
    };
    Outline::Multipart {
        subtype: subtype.to_owned(),
        start: content_type.get("start").map(str::to_owned),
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

fn leaf(payload: &Payload, part_id: &str, content_type: &Params) -> Leaf {
    let disposition = payload.field("Content-Disposition").map(Params::parse);
    let filename = Some(payload.filename.as_str())
        .filter(|name| !name.is_empty())
        .or_else(|| sent_filename(disposition.as_ref(), content_type));
    let content_id = payload.field("Content-ID").map(content_id::bare);
    let disposition = disposition.as_ref().map(|d| d.value.as_str());
    Leaf::new(part_id, &payload.mime_type, disposition, filename, content_id, payload.body.size)
}

#[cfg(test)]
mod tests;
