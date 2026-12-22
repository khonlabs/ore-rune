//! Requests to the web services an account is kept on: their APIs, and the servers it signs in
//! with. Each request is made whole, on the worker that asks, and answered whole
//! ([`Http::send`]); an answer written while it is read, as a model's is, can be taken piece by
//! piece instead, and left off ([`Http::listen`]).

use std::io::{self, Read};
use std::time::Duration;

use ureq::{Body, http};

use crate::{FetchError, Web};

/// The longest a connection to an API takes nothing more of a request before it is given up. One
/// that takes some goes on, however slowly: a large message over a slow connection.
pub const STUCK: Duration = Duration::from_secs(60);

/// The longest an API keeps quiet before it is given up, with nothing more of its answer coming:
/// one that thinks before it answers, as a model does, is quiet a good while.
pub const QUIET: Duration = Duration::from_secs(5 * 60);

/// The most bytes an API's answer has: a message of the largest size mail servers take, written
/// out as text, with room to spare.
pub const MAX_ANSWER: u64 = 96 * 1024 * 1024;

/// The most of an answer handed over at once while it is listened to.
const PIECE: usize = 8 * 1024;

/// What a request asks of what it names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
    Put,
    Patch,
    Delete,
}

/// One request to a web service.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub method: Method,
    pub url: String,
    pub headers: Vec<(&'static str, String)>,
    /// What it sends; empty for none.
    pub body: Vec<u8>,
}

impl Request {
    pub fn new(method: Method, url: impl Into<String>) -> Self {
        Self { method, url: url.into(), headers: Vec::new(), body: Vec::new() }
    }

    pub fn get(url: impl Into<String>) -> Self {
        Self::new(Method::Get, url)
    }

    pub fn post(url: impl Into<String>) -> Self {
        Self::new(Method::Post, url)
    }

    pub fn header(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.headers.push((name, value.into()));
        self
    }

    /// Sends `body`, of `content_type`.
    pub fn body(mut self, content_type: &str, body: impl Into<Vec<u8>>) -> Self {
        self.headers.push(("Content-Type", content_type.to_owned()));
        self.body = body.into();
        self
    }
}

/// What a web service answered: any status, its refusals included, with what it said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    /// What the body is, as the service said (`application/json; charset=UTF-8`), when it said.
    pub content_type: Option<String>,
    pub body: Vec<u8>,
}

impl Response {
    /// Whether the service did what was asked.
    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

/// What sends requests to web services: [`Web`], or a stand-in where nothing may go out.
pub trait Http: Send + Sync {
    /// The service's answer to `request`, whatever its status. An error only where nothing came:
    /// no connection, an address that isn't secure, an answer past [`MAX_ANSWER`].
    fn send(&self, request: &Request) -> Result<Response, FetchError>;

    /// The service's answer to `request` as it comes, each piece handed to `hear` when it
    /// arrives: the status it answered with, once the answer ended. `hear` says whether to go
    /// on; told no, the rest is not read. An error as for [`send`](Self::send), and where the
    /// answer broke off. A stand-in may hand its whole answer over as one piece, as this does.
    fn listen(&self, request: &Request, hear: &mut dyn FnMut(&[u8]) -> bool) -> Result<u16, FetchError> {
        let response = self.send(request)?;
        hear(&response.body);
        Ok(response.status)
    }
}

impl Http for Web {
    fn send(&self, request: &Request) -> Result<Response, FetchError> {
        let mut response = self.ask(request)?;
        let status = response.status().as_u16();
        let content_type =
            response.headers().get(http::header::CONTENT_TYPE).and_then(|value| value.to_str().ok()).map(str::to_owned);
        let body = response.body_mut();
        if body.content_length().is_some_and(|length| length > MAX_ANSWER) {
            return Err(FetchError::TooLarge);
        }
        Ok(Response { status, content_type, body: body.with_config().limit(MAX_ANSWER).read_to_vec()? })
    }

    fn listen(&self, request: &Request, hear: &mut dyn FnMut(&[u8]) -> bool) -> Result<u16, FetchError> {
        let mut response = self.ask(request)?;
        let status = response.status().as_u16();
        hand_over(response.body_mut().with_config().limit(MAX_ANSWER).reader(), hear)?;
        Ok(status)
    }
}

/// Hands what `answer` gives to `hear`, a piece at a time as it comes, until it ends or `hear`
/// says to stop.
fn hand_over(mut answer: impl Read, hear: &mut dyn FnMut(&[u8]) -> bool) -> Result<(), FetchError> {
    let mut piece = [0; PIECE];
    loop {
        match answer.read(&mut piece) {
            Ok(0) => return Ok(()),
            Ok(read) if hear(&piece[..read]) => {}
            Ok(_) => return Ok(()),
            Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
            Err(err) => return Err(ureq::Error::from(err).into()),
        }
    }
}

impl Web {
    /// Makes `request`: the service's answer, its body not yet read.
    fn ask(&self, request: &Request) -> Result<http::Response<Body>, FetchError> {
        let method = match request.method {
            Method::Get => http::Method::GET,
            Method::Post => http::Method::POST,
            Method::Put => http::Method::PUT,
            Method::Patch => http::Method::PATCH,
            Method::Delete => http::Method::DELETE,
        };
        let agent = match route(&request.url)? {
            Route::Secure => &self.api,
            Route::Local => &self.local,
        };
        let mut builder = http::Request::builder().method(method).uri(request.url.as_str());
        for (name, value) in &request.headers {
            builder = builder.header(*name, value.as_str());
        }
        let built = |body| builder.body(body).map_err(|err| FetchError::Unreachable(err.to_string()));
        let response =
            if request.body.is_empty() { agent.run(built(&[][..])?) } else { agent.run(built(&request.body[..])?) }?;
        Ok(response)
    }
}

/// Which agent a request goes through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Route {
    /// Any address but a plain `http:` one: the agent that asks only over `https:`.
    Secure,
    /// A plain `http:` address on this computer itself.
    Local,
}

/// The agent `url` goes through: plain `http:` only to this computer, never to another.
fn route(url: &str) -> Result<Route, FetchError> {
    let uri: http::Uri = url.parse().map_err(|err: http::uri::InvalidUri| FetchError::Unreachable(err.to_string()))?;
    if uri.scheme() != Some(&http::uri::Scheme::HTTP) {
        return Ok(Route::Secure);
    }
    let host = uri.host().unwrap_or_default();
    let host = host.strip_prefix('[').and_then(|host| host.strip_suffix(']')).unwrap_or(host);
    let loopback = host.eq_ignore_ascii_case("localhost")
        || host.parse::<std::net::IpAddr>().is_ok_and(|address| address.is_loopback());
    if loopback { Ok(Route::Local) } else { Err(FetchError::NotSecure) }
}

#[cfg(test)]
mod tests;
