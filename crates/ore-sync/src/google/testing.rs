//! (Tests only.) Google, as far as tests of its APIs go: its token server, the access tokens of an
//! account signed in through it, and an API answering as a test says ([`Scripted`]).

use std::sync::{Arc, Mutex};

use jiff::Timestamp;
use ore_core::adding::GoogleClient;
use ore_core::{Secret, ServerError};
use ore_mime::part;
use ore_net::{FetchError, Http, Method, Request, Response};
use ore_oauth::{AccessTokens, Clock, Grant, Keep};

use super::client;

/// A client registered at Google as `id`.
pub(crate) fn registered(id: &str) -> GoogleClient {
    GoogleClient { id: id.to_owned(), secret: Secret::new("shh"), project: None }
}

/// What Google's token server answers `request`, when it is one for it: a new access token at each
/// trade (`token-1`, `token-2`, …), counted in `trades`.
pub(crate) fn token_server(request: &Request, trades: &mut u32) -> Option<Response> {
    (request.url == client(&registered("")).token).then(|| {
        *trades += 1;
        answer(200, &format!(r#"{{"access_token":"token-{trades}","expires_in":3600}}"#))
    })
}

/// The access tokens of an account signed in to Google through `http`, its refresh token kept in
/// memory.
pub(crate) fn tokens(http: Arc<dyn Http>) -> Arc<AccessTokens> {
    kept_tokens(http, &Kept::default())
}

/// The access tokens of an account signed in to Google through `http`, its refresh token kept in
/// `kept`.
pub(crate) fn kept_tokens(http: Arc<dyn Http>, kept: &Kept) -> Arc<AccessTokens> {
    let clock: Clock = Arc::new(|| Timestamp::from_second(1_800_000_000).unwrap());
    Arc::new(AccessTokens::new(http, kept.clone(), clock))
}

/// Where an account's refresh token is kept in memory: the one it signed in with, until it signs
/// in again.
#[derive(Clone)]
pub(crate) struct Kept(Arc<Mutex<Secret>>);

impl Kept {
    /// The person signed in again: a new refresh token is kept.
    pub fn sign_in_again(&self) {
        *self.0.lock().unwrap() = Secret::new("refresh-again");
    }
}

impl Default for Kept {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(Secret::new("refresh"))))
    }
}

impl Keep for Kept {
    fn read(&self) -> Result<Grant, ServerError> {
        Ok(Grant { client: client(&registered("ore")), refresh: self.0.lock().unwrap().clone() })
    }

    fn replace(&self, old: &Grant, new: &Secret) -> Result<bool, ServerError> {
        let mut kept = self.0.lock().unwrap();
        let replaces = *kept == old.refresh;
        if replaces {
            *kept = new.clone();
        }
        Ok(replaces)
    }
}

/// A JSON answer with `status`.
pub(crate) fn answer(status: u16, json: &str) -> Response {
    Response {
        status,
        content_type: Some("application/json; charset=UTF-8".to_owned()),
        retry_after: None,
        body: json.as_bytes().to_vec(),
    }
}

/// An answer with `status` and nothing in it, which Google's servers call a page all the same.
pub(crate) fn nothing(status: u16) -> Response {
    Response { status, content_type: Some("text/html; charset=UTF-8".to_owned()), retry_after: None, body: Vec::new() }
}

/// One of Google's APIs turning a request down with `status` for `reason`, saying `message`, in the
/// words they all say it in.
pub(crate) fn refusing(status: u16, reason: &str, message: &str) -> Response {
    let why = serde_json::json!({ "domain": "global", "reason": reason, "message": message });
    let error = serde_json::json!({ "code": status, "message": message, "errors": [why] });
    answer(status, &serde_json::json!({ "error": error }).to_string())
}

/// What one of Google's APIs answers a batch, `body` of `content_type`: each part a request,
/// answered by a part holding what `answer` gives for its method, its path with its query, the type
/// of what it carries and that.
pub(crate) fn batched(
    content_type: &str,
    body: &[u8],
    mut answer: impl FnMut(Method, &str, Option<&str>, &[u8]) -> Response,
) -> Response {
    let entity = [b"Content-Type: ", content_type.as_bytes(), b"\r\n\r\n", body].concat();
    let mut answers = String::new();
    for asked in &part::parse(&entity).children {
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
        let Response { status, body, .. } = answer(method, path, inner_type, inner_body.as_bytes());
        answers += &format!(
            "--batch_fake\r\nContent-Type: application/http\r\nContent-ID: <response-{}>\r\n\r\n\
             HTTP/1.1 {status} Answer\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{}\r\n",
            asked.content_id().unwrap_or_default(),
            String::from_utf8_lossy(&body)
        );
    }
    answers += "--batch_fake--\r\n";
    let content_type = Some("multipart/mixed; boundary=batch_fake".to_owned());
    Response { status: 200, content_type, retry_after: None, body: answers.into_bytes() }
}

/// The access token `request` carries.
pub(crate) fn authorization(request: &Request) -> Option<&str> {
    request.headers.iter().find(|(name, _)| *name == "Authorization").map(|(_, value)| value.as_str())
}

/// One of Google's APIs answering each request with the next of the answers it was given; out of
/// answers, it can't be reached. Its token server is beside it ([`token_server`]).
pub(crate) struct Scripted {
    trades: Mutex<u32>,
    answers: Mutex<Vec<Result<Response, FetchError>>>,
    asked: Mutex<Vec<Request>>,
}

impl Scripted {
    pub fn answering(answers: Vec<Response>) -> Arc<Self> {
        Self::meeting(answers.into_iter().map(Ok).collect())
    }

    /// As [`Scripted::answering`], with requests whose answer never comes among them.
    pub fn meeting(answers: Vec<Result<Response, FetchError>>) -> Arc<Self> {
        Arc::new(Self { trades: Mutex::new(0), answers: Mutex::new(answers), asked: Mutex::default() })
    }

    /// The requests asked of the API, in order, without those of the token server.
    pub fn asked(&self) -> Vec<Request> {
        self.asked.lock().unwrap().clone()
    }

    /// How many access tokens the token server handed out.
    pub fn trades(&self) -> u32 {
        *self.trades.lock().unwrap()
    }
}

impl Http for Scripted {
    fn send(&self, request: &Request) -> Result<Response, FetchError> {
        if let Some(traded) = token_server(request, &mut self.trades.lock().unwrap()) {
            return Ok(traded);
        }
        self.asked.lock().unwrap().push(request.clone());
        let mut answers = self.answers.lock().unwrap();
        if answers.is_empty() { Err(FetchError::Unreachable("no answer".to_owned())) } else { answers.remove(0) }
    }
}
