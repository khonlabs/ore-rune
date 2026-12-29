//! Many reads of a Google API in one: a batch, whose `multipart/mixed` body holds each request
//! written out as HTTP, and is answered by a body of the same kind, each answer matched to its
//! request by Content-ID (RFC 2046 §5.1). Google takes far more at a time, but runs a batch's
//! requests together, and a few dozen at once trip Gmail's limit on what one account may run
//! together: a batch holds [`MOST`].
//!
//! A batch only reads. Google runs its requests side by side, each finding the account as it was
//! before the others: changes run so undo each other, as a conversation kept in Gmail's Inbox by
//! requests that each took one of its messages out shows (the Gmail session's `changing`).
//!
//! Those it couldn't do while running the others (too many at once, a server busy for a moment) are
//! asked again in a batch of their own once the account may, and one whose access token ran out
//! meanwhile on its own, with a new one ([`Google::batch`]).

use jiff::Timestamp;
use ore_core::ServerError;
use ore_mime::part;
use ore_net::{Request, Response};

use super::{Google, Limit, limit};
use crate::quota::{Sent, TRIES, Units};

/// The most requests one batch holds.
pub(crate) const MOST: usize = 20;

/// One request of a batch: a read of `path`, under the API's host and with its query, and what its
/// method costs of the account's quota.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Item {
    pub path: String,
    pub units: Units,
}

impl Item {
    pub fn get(path: String, units: Units) -> Self {
        Self { path, units }
    }
}

impl Google {
    /// What the API answers each of `items`, asked in batches, in the order asked, each to be read as
    /// an answer to it alone. Fails when a batch does as a whole.
    pub fn batch(&self, items: &[Item]) -> Result<Vec<Response>, ServerError> {
        let mut answered = Vec::with_capacity(items.len());
        for batch in items.chunks(MOST) {
            answered.extend(self.batch_of(batch)?);
        }
        Ok(answered)
    }

    /// What the API answers each of `items`, one batch of them. Those it turned down for asking too
    /// much while the batch ran are asked again, in a batch of their own, once the account may, up to
    /// [`TRIES`] times in all; those it failed on, once more. Failing on one says nothing of how much
    /// the account asks, and holds back nothing else it does. One whose access token ran out
    /// meanwhile is asked again on its own, which trades it.
    fn batch_of(&self, items: &[Item]) -> Result<Vec<Response>, ServerError> {
        let mut answered: Vec<Option<Response>> = vec![None; items.len()];
        let mut asking: Vec<usize> = (0..items.len()).collect();
        for round in 1..=TRIES {
            let (answers, sent) = self.ask_batch(&asking.iter().map(|&index| &items[index]).collect::<Vec<_>>())?;
            let mut again = Vec::new();
            // Turned down for asking too much, until when the last of them says.
            let mut throttled: Option<Option<Timestamp>> = None;
            for (index, answer) in asking.into_iter().zip(answers) {
                let limit = limit(answer.status, &answer.body);
                if let Some(Limit::Requests { until }) = limit {
                    throttled = throttled.max(Some(until));
                }
                let is_asked_again = (limit.is_some() && round < TRIES) || (answer.status >= 500 && round == 1);
                if is_asked_again {
                    again.push(index);
                }
                answered[index] = Some(if answer.status == 401 { self.single(&items[index])? } else { answer });
            }
            match throttled {
                Some(until) => self.throttled(sent, until),
                None => self.taken(sent),
            }
            if again.is_empty() {
                break;
            }
            asking = again;
        }
        answered.into_iter().collect::<Option<Vec<_>>>().ok_or_else(|| garbled(self.service.name))
    }

    /// The answer to each of `items`, asked in one batch, and when it went.
    fn ask_batch(&self, items: &[&Item]) -> Result<(Vec<Response>, Sent), ServerError> {
        let boundary = boundary(items);
        let request = Request::post(format!("{}{}", self.service.host, self.service.batch))
            .body(&format!("multipart/mixed; boundary={boundary}"), write(items, &boundary));
        let units = items.iter().map(|item| item.units).sum();
        let (response, sent) = self.send_when(request, units)?;
        if !response.is_success() {
            return Err(self.refusal(response.status, &response.body));
        }
        let content_type = response.content_type.as_deref().unwrap_or_default();
        let answers = read(content_type, &response.body, items.len()).ok_or_else(|| garbled(self.service.name))?;
        Ok((answers, sent))
    }

    /// `item` asked on its own.
    fn single(&self, item: &Item) -> Result<Response, ServerError> {
        self.send(Request::get(format!("{}{}", self.service.host, item.path)), item.units)
    }
}

/// The body of the batch asking for `items`, between `boundary`s ([`boundary`]), each named by where it
/// is in the batch.
fn write(items: &[&Item], boundary: &str) -> Vec<u8> {
    let mut body = String::new();
    for (index, item) in items.iter().enumerate() {
        body += &format!(
            "--{boundary}\r\nContent-Type: application/http\r\nContent-ID: <{index}>\r\n\r\n\
             GET {} HTTP/1.1\r\n\r\n\r\n",
            item.path
        );
    }
    body += &format!("--{boundary}--\r\n");
    body.into_bytes()
}

/// The answer to each of the `count` requests of a batch, in the order they were asked, from
/// `body`, a multipart body of `content_type`. None for a batch missing an answer, or one Ore can't
/// read.
fn read(content_type: &str, body: &[u8], count: usize) -> Option<Vec<Response>> {
    let entity = [b"Content-Type: ", content_type.as_bytes(), b"\r\n\r\n", body].concat();
    let root = part::parse(&entity);
    let mut answers: Vec<Option<Response>> = vec![None; count];
    // A body that isn't multipart has no parts: every answer is missing.
    for answered in &root.children {
        let index = answered.content_id().and_then(|id| id.strip_prefix("response-")).and_then(|i| i.parse().ok());
        if let (Some(slot), Some(answer)) = (index.and_then(|i: usize| answers.get_mut(i)), answer(&answered.body)) {
            *slot = Some(answer);
        }
    }
    answers.into_iter().collect()
}

/// A boundary that none of `items` holds, so none of them ends its part early.
fn boundary(items: &[&Item]) -> String {
    let mut attempt = 0_u64;
    loop {
        let boundary = format!("=_ore_batch_{attempt}");
        if items.iter().all(|item| !item.path.contains(&boundary)) {
            return boundary;
        }
        attempt += 1;
    }
}

/// The HTTP answer `bytes` hold: its status line, header fields, an empty line and its body.
fn answer(bytes: &[u8]) -> Option<Response> {
    let line_end = memchr::memchr(b'\n', bytes)?;
    let status = std::str::from_utf8(&bytes[..line_end]).ok()?.split_whitespace().nth(1)?.parse().ok()?;
    let rest = &bytes[line_end + 1..];
    let (_, body_start) = part::header_boundary(rest);
    Some(Response { status, content_type: None, retry_after: None, body: rest[body_start..].to_vec() })
}

/// Why a batch whose answer Ore can't take apart failed, asked of the API called `name`.
fn garbled(name: &str) -> ServerError {
    ServerError::Garbled(format!("{name} answered a batch of requests in a way Ore couldn’t read."))
}

#[cfg(test)]
mod tests;
