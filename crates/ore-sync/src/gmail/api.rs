//! Asking Gmail's API on an account's behalf. Every request carries the account's access token;
//! one the API turns down as no longer good is traded for a new one and the request asked once
//! more. What the API answers is read as JSON, and its refusals are put in the store's terms
//! ([`ServerError`]). A request for what Gmail has nothing of (404) is answered with nothing, for
//! the caller to say what that means.
//!
//! Each request costs the account's quota what Google's table says its method costs ([`cost`]),
//! and the account's requests, from whichever of its workers, spend from one allowance of it
//! ([`Quota`](crate::quota::Quota)).
//!
//! Reads of many messages go in batches ([`batch`]), which cost what the requests in them do.
//! Gmail runs a batch's requests together: those it couldn't do while running the others (too many
//! at once, a server busy for a moment) are asked again in a batch of their own once the account
//! may, and one whose access token ran out meanwhile on its own, with a new one. Changes never go
//! in one: each is one request of its own ([`changing`](super::changing)).
//!
//! A request whose answer never came may have been done: asked again, most requests do nothing
//! more, and their failure is Gmail unavailable for now. A whole message, which sent twice goes
//! twice, goes in an upload that says what became of it ([`uploading`](super::uploading)).

use std::sync::Arc;
use std::time::Duration;

use ore_core::{ServerError, Timestamp};
use ore_mime::builder::Built;
use ore_net::{Http, Method, Progress, Request, Response};
use ore_oauth::AccessTokens;
use serde::Deserialize;
use serde::de::DeserializeOwned;

use super::batch::{self, Answer, Item};
use crate::SendError;
use crate::google::{self, Google, Limit, Service, limit};
pub(super) use crate::google::{asked_again, query};
use crate::quota::{Budget, Sent, TRIES, Timer, Units};

/// Gmail, as what goes wrong asking it is told, and what Ore spends of the quota Gmail gives each
/// account: 6,000 units a minute.
static GMAIL: Service = Service {
    name: "Gmail",
    reaches: "mail",
    allows: "read and organize this account’s mail",
    budget: Budget::under(6_000),
};

/// What each of Gmail's methods Ore asks costs of an account's quota, in Google's units
/// (developers.google.com/workspace/gmail/api/reference/quota). Reading a message or a conversation
/// whole (`full`, `raw`) costs three times what reading only its header fields does.
pub(super) mod cost {
    use crate::quota::Units;

    /// `getProfile`.
    pub const PROFILE: Units = 1;
    /// `labels.list`.
    pub const LABELS: Units = 1;
    /// `settings.sendAs.list`.
    pub const SEND_AS: Units = 1;
    /// `history.list`.
    pub const HISTORY: Units = 2;
    /// `messages.list`.
    pub const LIST: Units = 5;
    /// `drafts.list`.
    pub const DRAFTS: Units = 5;
    /// `messages.modify`.
    pub const MODIFY: Units = 5;
    /// `drafts.create`.
    pub const NEW_DRAFT: Units = 10;
    /// `drafts.delete`.
    pub const DELETE_DRAFT: Units = 10;
    /// `messages.get`, `minimal` or `metadata`.
    pub const MESSAGE_MINIMAL: Units = 20;
    /// `messages.batchModify`.
    pub const BATCH_MODIFY: Units = 50;
    /// `messages.get`, `full` or `raw`.
    pub const MESSAGE: Units = 60;
    /// `messages.send`.
    pub const SEND: Units = 100;
    /// `threads.get`, `full`.
    pub const THREAD: Units = 120;
}

/// Where Gmail's API answers.
const HOST: &str = "https://gmail.googleapis.com";
/// The account's mailbox: what every request names what it asks of under.
pub(super) const MAILBOX: &str = "/gmail/v1/users/me";
/// The same, for a request that opens the upload of a whole message.
const UPLOAD: &str = "/upload/gmail/v1/users/me";
/// What a whole message is, as a request that carries one says.
const MESSAGE: &str = "message/rfc822";
/// Where a batch of requests goes.
const BATCH: &str = "/batch/gmail/v1";

/// Why a message isn't taken that Gmail has nothing of the place or the conversation for.
pub(super) const NOWHERE: &str = "Gmail has nowhere to take the message.";

/// What Gmail answered one request of a batch: what it has there, none when it has nothing, or why
/// it failed on that one alone.
pub(super) type Answered = Result<Option<Vec<u8>>, ServerError>;

/// The way to an account's mailbox on Gmail. Each clone asks with the same access token, and
/// spends from the same allowance of the account's quota.
#[derive(Clone)]
pub(crate) struct Api {
    google: Google,
}

impl Api {
    pub fn new(http: Arc<dyn Http>, tokens: Arc<AccessTokens>, timer: Arc<dyn Timer>) -> Self {
        Self { google: Google::new(http, tokens, &GMAIL, timer) }
    }

    /// The same way, for what Ore reads on its own: it leaves the person room in the quota, and goes
    /// after what they ask.
    pub fn in_background(&self) -> Self {
        Self { google: self.google.in_background() }
    }

    /// What Gmail has at `path`, under the account's mailbox and with its query, asked of a method
    /// costing `units`; none when it has nothing there.
    pub fn get<T: DeserializeOwned>(&self, path: &str, units: Units) -> Result<Option<T>, ServerError> {
        let request = Request::get(format!("{HOST}{MAILBOX}{path}"));
        let body = self.google.found(self.google.send(request, units)?)?;
        body.as_deref().map(read).transpose()
    }

    /// What Gmail answers at `path` as [`Self::get`] does, unread and up to `most` bytes long: none
    /// when it has nothing there.
    pub fn bytes(&self, path: &str, most: u64, units: Units) -> Result<Option<Vec<u8>>, ServerError> {
        let request = Request::get(format!("{HOST}{MAILBOX}{path}")).taking(most);
        self.google.found(self.google.send(request, units)?)
    }

    /// Sends `json` to `path`, under the account's mailbox, by a method costing `units`: what Gmail
    /// answered; none when it has nothing there.
    pub fn post(&self, path: &str, json: &serde_json::Value, units: Units) -> Result<Option<Vec<u8>>, ServerError> {
        let request =
            Request::post(format!("{HOST}{MAILBOX}{path}")).body("application/json", json.to_string().into_bytes());
        self.google.found(self.google.send(request, units)?)
    }

    /// Deletes what `path` names, by a method costing `units`: whether Gmail had it.
    pub fn delete(&self, path: &str, units: Units) -> Result<bool, ServerError> {
        let request = Request::new(Method::Delete, format!("{HOST}{MAILBOX}{path}"));
        Ok(self.google.found(self.google.send(request, units)?)?.is_some())
    }

    /// Opens the upload of a message of `size` bytes to `path`, by a method costing `units`, with
    /// `metadata`, what Gmail is to do with it: where Gmail takes it. It does nothing until it has it
    /// whole.
    pub fn open_upload(
        &self,
        path: &str,
        metadata: &serde_json::Value,
        size: usize,
        units: Units,
    ) -> Result<String, ServerError> {
        let url = format!("{HOST}{UPLOAD}{path}{}", query(&[("uploadType", "resumable")]));
        let request = Request::post(url)
            .header("X-Upload-Content-Type", MESSAGE)
            .header("X-Upload-Content-Length", size.to_string())
            .body("application/json; charset=UTF-8", metadata.to_string());
        let Progress { response, place, .. } = self.google.upload(request, units).map_err(asked_again)?;
        if self.google.found(response)?.is_none() {
            return Err(ServerError::Refused(NOWHERE.to_owned()));
        }
        place.ok_or_else(|| ServerError::Garbled("Gmail didn’t say where it takes the message.".to_owned()))
    }

    /// What Gmail answers on being handed `message` at `place`, from its byte `from` on.
    pub fn put(&self, place: &str, message: &Built, from: usize) -> Result<Progress, SendError> {
        let mut body = message.bytes();
        let size = body.len();
        body.drain(..from);
        let request = Request::new(Method::Put, place).body(MESSAGE, body);
        let request = match from {
            0 => request,
            from => request.header("Content-Range", format!("bytes {from}-{}/{size}", size - 1)),
        };
        self.google.upload(request, 0)
    }

    /// What Gmail answers on being asked how much it has of the message of `size` bytes it takes at
    /// `place`, or what became of it.
    pub fn how_far(&self, place: &str, size: usize) -> Result<Progress, SendError> {
        let request = Request::new(Method::Put, place).header("Content-Range", format!("bytes */{size}"));
        self.google.upload(request, 0)
    }

    /// Waits `how_long` on the thread that asks.
    pub fn wait(&self, how_long: Duration) {
        self.google.wait(how_long);
    }

    /// What Gmail turning a request down in `response` means.
    pub fn refusal(&self, response: &Response) -> ServerError {
        self.google.refusal(response.status, &response.body)
    }

    /// What Gmail answers each of `items`, asked in batches, in the order asked: none for each it
    /// has nothing of, and why for each it failed on alone. What turns the account away, or tells
    /// Ore to slow down, fails them all.
    pub fn batch(&self, items: &[Item]) -> Result<Vec<Answered>, ServerError> {
        let mut answered = Vec::with_capacity(items.len());
        for batch in items.chunks(batch::MOST) {
            answered.extend(self.batch_of(batch)?);
        }
        Ok(answered)
    }

    /// What Gmail answers each of `items`, one batch of them. Those it turned down for asking too much
    /// while the batch ran are asked again, in a batch of their own, once the account may, up to
    /// [`TRIES`] times in all; those it failed on, once more. Failing on one message says nothing of
    /// how much the account asks, and holds back nothing else it does. One whose access token ran
    /// out meanwhile is asked again on its own, which trades it.
    fn batch_of(&self, items: &[Item]) -> Result<Vec<Answered>, ServerError> {
        let mut answered = vec![Ok(None); items.len()];
        let mut asking: Vec<usize> = (0..items.len()).collect();
        for round in 1..=TRIES {
            let (answers, sent) = self.ask_batch(&asking.iter().map(|&index| &items[index]).collect::<Vec<_>>())?;
            let mut again = Vec::new();
            // Turned down for asking too much, until when the last of them says.
            let mut throttled: Option<Option<Timestamp>> = None;
            for (index, Answer { status, body }) in asking.into_iter().zip(answers) {
                let limit = limit(status, &body);
                if let Some(Limit::Requests { until }) = limit {
                    throttled = throttled.max(Some(until));
                }
                answered[index] = match status {
                    401 => Ok(self.single(&items[index])?),
                    _ if (limit.is_some() && round < TRIES) || (status >= 500 && round == 1) => {
                        again.push(index);
                        continue;
                    }
                    _ => match self.google.found(Response { status, content_type: None, retry_after: None, body }) {
                        Err(error @ (ServerError::Unavailable(_) | ServerError::Refused(_))) => Err(error),
                        found => Ok(found?),
                    },
                };
            }
            match throttled {
                Some(until) => self.google.throttled(sent, until),
                None => self.google.taken(sent),
            }
            if again.is_empty() {
                break;
            }
            asking = again;
        }
        Ok(answered)
    }

    /// The answer to each of `items`, asked in one batch, and when it went.
    fn ask_batch(&self, items: &[&Item]) -> Result<(Vec<Answer>, Sent), ServerError> {
        let boundary = batch::boundary(items);
        let request = Request::post(format!("{HOST}{BATCH}"))
            .body(&format!("multipart/mixed; boundary={boundary}"), batch::write(items, &boundary));
        let units = items.iter().map(|item| item.units).sum();
        let (response, sent) = self.google.send_when(request, units)?;
        if !response.is_success() {
            return Err(self.google.refusal(response.status, &response.body));
        }
        let answers = batch::read(response.content_type.as_deref().unwrap_or_default(), &response.body, items.len())?;
        Ok((answers, sent))
    }

    /// `item` asked on its own.
    fn single(&self, item: &Item) -> Result<Option<Vec<u8>>, ServerError> {
        self.google.found(self.google.send(Request::get(format!("{HOST}{}", item.path)), item.units)?)
    }
}

/// `body`, JSON Gmail answered, read as `T`.
pub(super) fn read<'a, T: Deserialize<'a>>(body: &'a [u8]) -> Result<T, ServerError> {
    google::read(&GMAIL, body)
}

#[cfg(test)]
mod tests;
