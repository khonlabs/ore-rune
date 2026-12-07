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

use ore_core::ServerError;
use ore_net::{Http, Method, Request, Response};
use ore_oauth::AccessTokens;
use serde::de::DeserializeOwned;

use super::batch::{self, Answer, Item, Part};
use crate::SendError;
use crate::google::{self, Google, Service, is_throttled};
pub(super) use crate::google::{asked_again, query};

/// Gmail, as what goes wrong asking it is told.
const GMAIL: Service = Service { name: "Gmail", reaches: "mail", allows: "read and organize this account’s mail" };

/// Where Gmail's API answers.
const HOST: &str = "https://gmail.googleapis.com";
/// The account's mailbox: what every request names what it asks of under.
pub(super) const MAILBOX: &str = "/gmail/v1/users/me";
/// The same, for requests that send a whole message.
const UPLOAD: &str = "/upload/gmail/v1/users/me";
/// Where a batch of requests goes.
const BATCH: &str = "/batch/gmail/v1";

/// The way to an account's mailbox on Gmail. Each clone asks with the same access token.
#[derive(Clone)]
pub(crate) struct Api {
    google: Google,
}

impl Api {
    pub fn new(http: Arc<dyn Http>, tokens: Arc<AccessTokens>) -> Self {
        Self { google: Google::new(http, tokens, &GMAIL) }
    }

    /// What Gmail has at `path`, under the account's mailbox and with its query; none when it has
    /// nothing there.
    pub fn get<T: DeserializeOwned>(&self, path: &str) -> Result<Option<T>, ServerError> {
        let body = self.google.found(self.google.send(Request::get(format!("{HOST}{MAILBOX}{path}")))?)?;
        body.as_deref().map(read).transpose()
    }

    /// Deletes what `path` names: whether Gmail had it.
    pub fn delete(&self, path: &str) -> Result<bool, ServerError> {
        let request = Request::new(Method::Delete, format!("{HOST}{MAILBOX}{path}"));
        Ok(self.google.found(self.google.send(request)?)?.is_some())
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
        self.google
            .found(self.google.ask(request)?)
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
                    Answer { status, body } => self.google.found(Response { status, content_type: None, body })?,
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
        let response = self.google.send(request)?;
        if !response.is_success() {
            return Err(self.google.refusal(response.status, &response.body));
        }
        batch::read(response.content_type.as_deref().unwrap_or_default(), &response.body, items.len())
    }

    /// `item` asked on its own.
    fn single(&self, item: &Item) -> Result<Option<Vec<u8>>, ServerError> {
        let mut request = Request::new(item.method, format!("{HOST}{}", item.path));
        if let Some(json) = &item.json {
            request = request.body("application/json", json.clone());
        }
        self.google.found(self.google.send(request)?)
    }
}

/// `body`, JSON Gmail answered, read as `T`.
pub(super) fn read<T: DeserializeOwned>(body: &[u8]) -> Result<T, ServerError> {
    google::read(&GMAIL, body)
}

#[cfg(test)]
mod tests;
