//! Asking Gmail's API on an account's behalf. Every request carries the account's access token;
//! one the API turns down as no longer good is traded for a new one and the request asked once
//! more. What the API answers is read as JSON, and its refusals are put in the store's terms
//! ([`ServerError`]). A request for what Gmail has nothing of (404) is answered with nothing, for
//! the caller to say what that means.
//!
//! Requests for many messages go in batches ([`batch`]). Gmail runs a batch's requests together:
//! one it couldn't do while running the others is asked again on its own.
//!
//! A request whose answer never came may have been done: asked again, most requests do nothing
//! more, and their failure is Gmail unavailable for now. A message sent in whole says so instead
//! ([`Api::upload`]): sent twice, it goes twice.

use std::sync::Arc;

use ore_core::{Secret, ServerError};
use ore_net::{FetchError, Http, Method, Request, Response};
use ore_oauth::AccessTokens;
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde::Deserialize;
use serde::de::DeserializeOwned;

use super::batch::{self, Answer, Item, Part};
use crate::SendError;

/// Where Gmail's API answers.
const HOST: &str = "https://gmail.googleapis.com";
/// The account's mailbox: what every request names what it asks of under.
pub(super) const MAILBOX: &str = "/gmail/v1/users/me";
/// The same, for requests that send a whole message.
const UPLOAD: &str = "/upload/gmail/v1/users/me";
/// Where a batch of requests goes.
const BATCH: &str = "/batch/gmail/v1";

/// What a query's values keep as they are: what an address never needs escaped (RFC 3986 §2.3).
const UNRESERVED: &AsciiSet = &NON_ALPHANUMERIC.remove(b'-').remove(b'.').remove(b'_').remove(b'~');

/// Why Gmail turns down a request when an account asks too much too fast.
const THROTTLED: [&str; 4] = ["rateLimitExceeded", "userRateLimitExceeded", "dailyLimitExceeded", "quotaExceeded"];

/// The way to an account's mailbox on Gmail. Each clone asks with the same access token.
#[derive(Clone)]
pub(crate) struct Api {
    http: Arc<dyn Http>,
    tokens: Arc<AccessTokens>,
}

impl Api {
    pub fn new(http: Arc<dyn Http>, tokens: Arc<AccessTokens>) -> Self {
        Self { http, tokens }
    }

    /// What Gmail has at `path`, under the account's mailbox and with its query; none when it has
    /// nothing there.
    pub fn get<T: DeserializeOwned>(&self, path: &str) -> Result<Option<T>, ServerError> {
        let body = found(self.send(Request::get(format!("{HOST}{MAILBOX}{path}")))?)?;
        body.as_deref().map(read).transpose()
    }

    /// Deletes what `path` names: whether Gmail had it.
    pub fn delete(&self, path: &str) -> Result<bool, ServerError> {
        let request = Request::new(Method::Delete, format!("{HOST}{MAILBOX}{path}"));
        Ok(found(self.send(request)?)?.is_some())
    }

    /// Sends `message`, as RFC 5322 source, to `path` with `metadata`, what Gmail is to do with it:
    /// what Gmail answered. Uncertain when the answer never came: Gmail may have it.
    pub fn upload(&self, path: &str, metadata: &serde_json::Value, message: &[u8]) -> Result<Vec<u8>, SendError> {
        let metadata = metadata.to_string().into_bytes();
        let boundary = batch::boundary(&[&metadata, message]);
        let parts = [
            Part { fields: vec![("Content-Type", "application/json; charset=UTF-8".to_owned())], content: &metadata },
            Part { fields: vec![("Content-Type", "message/rfc822".to_owned())], content: message },
        ];
        let url = format!("{HOST}{UPLOAD}{path}{}", query(&[("uploadType", "multipart")]));
        let request = Request::post(url)
            .body(&format!("multipart/related; boundary={boundary}"), batch::multipart(&parts, &boundary));
        found(self.ask(request)?)
            .and_then(|answer| {
                answer.ok_or_else(|| ServerError::Refused("Gmail has nowhere to take the message.".to_owned()))
            })
            .map_err(SendError::TurnedBack)
    }

    /// What Gmail answers each of `items`, asked in batches, in the order asked: none for each it
    /// has nothing of. Any other refusal fails them all.
    pub fn batch(&self, items: &[Item]) -> Result<Vec<Option<Vec<u8>>>, ServerError> {
        let mut answered = Vec::with_capacity(items.len());
        for batch in items.chunks(batch::MOST) {
            let answers = self.ask_batch(batch)?;
            for (item, answer) in batch.iter().zip(answers) {
                answered.push(match answer {
                    // Not done while the batch ran (too many at once, a token that ran out
                    // meanwhile, a server busy for a moment): asked again on its own.
                    Answer { status, body } if status == 401 || is_throttled(status, &body) || status >= 500 => {
                        self.single(item)?
                    }
                    Answer { status, body } => found(Response { status, content_type: None, body })?,
                });
            }
        }
        Ok(answered)
    }

    fn ask_batch(&self, items: &[Item]) -> Result<Vec<Answer>, ServerError> {
        let contents: Vec<&[u8]> = items.iter().filter_map(|item| item.json.as_deref()).collect();
        let boundary = batch::boundary(&contents);
        let request = Request::post(format!("{HOST}{BATCH}"))
            .body(&format!("multipart/mixed; boundary={boundary}"), batch::write(items, &boundary));
        let response = self.send(request)?;
        if !response.is_success() {
            return Err(refusal(response.status, &response.body));
        }
        batch::read(response.content_type.as_deref().unwrap_or_default(), &response.body, items.len())
    }

    /// `item` asked on its own.
    fn single(&self, item: &Item) -> Result<Option<Vec<u8>>, ServerError> {
        let mut request = Request::new(item.method, format!("{HOST}{}", item.path));
        if let Some(json) = &item.json {
            request = request.body("application/json", json.clone());
        }
        found(self.send(request)?)
    }

    /// `request` sent with the account's access token, for a request asked again as safely as once.
    fn send(&self, request: Request) -> Result<Response, ServerError> {
        self.ask(request).map_err(asked_again)
    }

    /// `request` sent with the account's access token. One the API turns down (it ran out early,
    /// or was taken back) is traded for a new one, and the request sent once more.
    fn ask(&self, mut request: Request) -> Result<Response, SendError> {
        let token = self.tokens.token().map_err(SendError::TurnedBack)?;
        let authorization = request.headers.len();
        request.headers.push(("Authorization", bearer(&token)));
        let response = self.http.send(&request).map_err(unanswered)?;
        if response.status != 401 {
            return Ok(response);
        }
        self.tokens.rejected(&token);
        request.headers[authorization].1 = bearer(&self.tokens.token().map_err(SendError::TurnedBack)?);
        self.http.send(&request).map_err(unanswered)
    }
}

/// What a query with `pairs` adds to a path: none for none.
pub(super) fn query(pairs: &[(&str, &str)]) -> String {
    let pairs: Vec<String> =
        pairs.iter().map(|(name, value)| format!("{name}={}", utf8_percent_encode(value, UNRESERVED))).collect();
    if pairs.is_empty() { String::new() } else { format!("?{}", pairs.join("&")) }
}

/// `body`, JSON Gmail answered, read as `T`.
pub(super) fn read<T: DeserializeOwned>(body: &[u8]) -> Result<T, ServerError> {
    serde_json::from_slice(body)
        .map_err(|_| ServerError::Garbled("Gmail answered in a way Ore couldn’t read.".to_owned()))
}

fn bearer(token: &Secret) -> String {
    format!("Bearer {}", token.expose())
}

/// What `response` brought: what Gmail said when it did as asked, none when it has nothing there.
fn found(response: Response) -> Result<Option<Vec<u8>>, ServerError> {
    match response.status {
        200..=299 => Ok(Some(response.body)),
        404 => Ok(None),
        status => Err(refusal(status, &response.body)),
    }
}

/// How Gmail says why it turned a request down (Google's JSON error format).
#[derive(Deserialize)]
struct Refusal {
    error: Said,
}

#[derive(Deserialize)]
struct Said {
    #[serde(default)]
    message: String,
    #[serde(default)]
    errors: Vec<Reason>,
}

#[derive(Deserialize)]
struct Reason {
    #[serde(default)]
    reason: String,
}

/// Why Gmail turned a request down, by the reasons `body` gives.
fn reasons(body: &[u8]) -> Option<Said> {
    serde_json::from_slice::<Refusal>(body).ok().map(|refusal| refusal.error)
}

fn is_throttled(status: u16, body: &[u8]) -> bool {
    status == 429
        || status == 403
            && reasons(body).is_some_and(|said| said.errors.iter().any(|r| THROTTLED.contains(&r.reason.as_str())))
}

/// What Gmail turning a request down with `status` and `body` means for the account.
fn refusal(status: u16, body: &[u8]) -> ServerError {
    let said = reasons(body);
    let message = said.as_ref().map(|said| said.message.trim()).filter(|message| !message.is_empty());
    let why = |otherwise: String| message.map_or(otherwise, str::to_owned);
    let denied = said.as_ref().is_some_and(|said| said.errors.iter().any(|r| r.reason == "insufficientPermissions"));
    match status {
        401 => ServerError::SignInRefused("Google no longer lets Ore reach this account’s mail.".to_owned()),
        _ if is_throttled(status, body) => {
            ServerError::RateLimited("Gmail asked Ore to slow down for a while.".to_owned())
        }
        // The person didn't allow Ore all it asked for when they signed in.
        403 if denied => ServerError::SignInRefused(
            "Google didn’t let Ore read and organize this account’s mail: sign in again, and allow it.".to_owned(),
        ),
        500.. => ServerError::Unavailable(why(format!("Gmail isn’t answering right now ({status})."))),
        _ => ServerError::Refused(why(format!("Gmail answered {status}."))),
    }
}

/// What no answer from the API means: Gmail not asked, unavailable for now; asked, with the answer
/// lost on the way, uncertain; answered at a length Ore won't read, refused.
fn unanswered(error: FetchError) -> SendError {
    match error {
        FetchError::TooLarge => {
            SendError::TurnedBack(ServerError::Refused("Gmail’s answer is larger than Ore reads.".to_owned()))
        }
        FetchError::Unanswered(why) => SendError::Uncertain(format!("Gmail’s answer never came: {why}")),
        error => SendError::TurnedBack(ServerError::Unavailable(error.to_string())),
    }
}

/// What a request comes to where asking it again does no more than asking once: one that may have
/// been done is asked again later, Gmail being unavailable for now.
pub(super) fn asked_again(error: SendError) -> ServerError {
    match error {
        SendError::TurnedBack(error) => error,
        SendError::Uncertain(why) => ServerError::Unavailable(why),
    }
}

#[cfg(test)]
mod tests;
