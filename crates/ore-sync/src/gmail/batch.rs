//! Many reads of Gmail's API in one: a batch, whose `multipart/mixed` body holds each request
//! written out as HTTP, and is answered by a body of the same kind, each answer matched to its
//! request by Content-ID (RFC 2046 §5.1). Gmail takes up to 100 at a time, but runs a batch's
//! requests together, and a few dozen at once trip its limit on what one account may run together:
//! a batch holds [`MOST`]. The same multipart writing sends a message with what Gmail is to do with
//! it ([`multipart`]).
//!
//! A batch only reads. Gmail runs its requests side by side, each finding the account as it was
//! before the others: changes run so undo each other, as a conversation kept in the Inbox by
//! requests that each took one of its messages out shows ([`changing`](super::changing)).

use memchr::memmem;
use ore_core::ServerError;
use ore_mime::part;

use crate::quota::Units;

/// The most requests one batch holds.
pub(super) const MOST: usize = 20;

/// One request of a batch: a read of `path`, under the API's host and with its query, and what its
/// method costs of the account's quota.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Item {
    pub path: String,
    pub units: Units,
}

impl Item {
    pub fn get(path: String, units: Units) -> Self {
        Self { path, units }
    }
}

/// What one request of a batch was answered: its status, and what it said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Answer {
    pub status: u16,
    pub body: Vec<u8>,
}

/// One part of a multipart body: its header fields and its content, as sent.
pub(super) struct Part<'c> {
    pub fields: Vec<(&'static str, String)>,
    pub content: &'c [u8],
}

/// The body of the batch asking for `items`, between `boundary`s, each named by where it is in the
/// batch.
pub(super) fn write(items: &[&Item], boundary: &str) -> Vec<u8> {
    let requests: Vec<Vec<u8>> = items.iter().map(|&item| request(item)).collect();
    let parts: Vec<Part<'_>> = requests
        .iter()
        .enumerate()
        .map(|(index, request)| Part {
            fields: vec![("Content-Type", "application/http".to_owned()), ("Content-ID", format!("<{index}>"))],
            content: request,
        })
        .collect();
    multipart(&parts, boundary)
}

/// The answer to each of the `count` requests of a batch, in the order they were asked, from
/// `body`, a multipart body of `content_type`. A batch missing an answer, or one Ore can't read, is
/// garbled.
pub(super) fn read(content_type: &str, body: &[u8], count: usize) -> Result<Vec<Answer>, ServerError> {
    let entity = [b"Content-Type: ", content_type.as_bytes(), b"\r\n\r\n", body].concat();
    let root = part::parse(&entity);
    let mut answers: Vec<Option<Answer>> = vec![None; count];
    // A body that isn't multipart has no parts: every answer is missing.
    for answered in &root.children {
        let index = answered.content_id().and_then(|id| id.strip_prefix("response-")).and_then(|i| i.parse().ok());
        if let (Some(slot), Some(answer)) = (index.and_then(|i: usize| answers.get_mut(i)), answer(&answered.body)) {
            *slot = Some(answer);
        }
    }
    answers.into_iter().collect::<Option<Vec<_>>>().ok_or_else(garbled)
}

/// `parts` as a multipart body between `boundary`s, which none of them holds ([`boundary`]).
pub(super) fn multipart(parts: &[Part<'_>], boundary: &str) -> Vec<u8> {
    let mut body = Vec::new();
    for part in parts {
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        for (name, value) in &part.fields {
            body.extend_from_slice(format!("{name}: {value}\r\n").as_bytes());
        }
        body.extend_from_slice(b"\r\n");
        body.extend_from_slice(part.content);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    body
}

/// A boundary that none of `contents` holds, so none of them ends its part early.
pub(super) fn boundary(contents: &[&[u8]]) -> String {
    let mut attempt = 0_u64;
    loop {
        let boundary = format!("=_ore_batch_{attempt}");
        if contents.iter().all(|content| memmem::find(content, boundary.as_bytes()).is_none()) {
            return boundary;
        }
        attempt += 1;
    }
}

/// `item` written out as the HTTP request it is.
fn request(item: &Item) -> Vec<u8> {
    format!("GET {} HTTP/1.1\r\n\r\n", item.path).into_bytes()
}

/// The HTTP answer `bytes` hold: its status line, header fields, an empty line and its body.
fn answer(bytes: &[u8]) -> Option<Answer> {
    let line_end = memchr::memchr(b'\n', bytes)?;
    let status = std::str::from_utf8(&bytes[..line_end]).ok()?.split_whitespace().nth(1)?.parse().ok()?;
    let rest = &bytes[line_end + 1..];
    let (_, body_start) = part::header_boundary(rest);
    Some(Answer { status, body: rest[body_start..].to_vec() })
}

fn garbled() -> ServerError {
    ServerError::Garbled("Gmail answered a batch of requests in a way Ore couldn’t read.".to_owned())
}

#[cfg(test)]
mod tests;
