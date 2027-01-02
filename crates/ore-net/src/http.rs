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

/// The longest a service keeps quiet, with nothing more of its answer coming, before it is given up,
/// unless a request asks for longer ([`Request::quiet`]). An account's service answers in moments:
/// one quiet for longer is mostly a connection that died unsaid, as the computer slept or its
/// network changed, and all the account's work waits behind it.
pub const QUIET: Duration = Duration::from_secs(45);

/// [`QUIET`], for a request whose answer is worth a longer wait: one that takes the service a whole
/// message in, whose last bytes may still be on their way over a slow connection, or that does more
/// each time it goes, so that giving up on it leaves in doubt whether it was done.
pub const TAKING_IN: Duration = Duration::from_secs(2 * 60);

/// [`QUIET`], for a service that thinks before it answers, as a model does.
pub const THINKING: Duration = Duration::from_secs(5 * 60);

/// The longest a connection to a service is kept for the next request with nothing going over it: longer
/// than an account with nothing new leaves between two, so that asking it again and again is asking on one
/// connection.
pub const KEPT: Duration = Duration::from_secs(90);

/// The most bytes a request sends for the service to take in at once: with more, it is given
/// [`TAKING_IN`].
const LIGHT: usize = 256 * 1024;

/// The most bytes of an answer that are read, unpacked where it comes compressed, unless a request takes
/// more ([`Request::takes`]): many times the longest page an API lists, and no more than a computer has to
/// spare for one gone wrong.
pub const ANSWER: u64 = 32 * 1024 * 1024;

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
    /// The longest the service may keep quiet before the request is given up: until its answer
    /// starts, and between any two pieces of it.
    pub quiet: Duration,
    /// The most bytes its answer may have. A longer one isn't read.
    pub takes: u64,
}

impl Request {
    pub fn new(method: Method, url: impl Into<String>) -> Self {
        Self { method, url: url.into(), headers: Vec::new(), body: Vec::new(), quiet: QUIET, takes: ANSWER }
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

    /// Sends `body`, of `content_type`, giving the service the time to take in a large one.
    pub fn body(mut self, content_type: &str, body: impl Into<Vec<u8>>) -> Self {
        self.headers.push(("Content-Type", content_type.to_owned()));
        self.body = body.into();
        if self.body.len() > LIGHT { self.quiet_for(TAKING_IN) } else { self }
    }

    /// Lets the service keep quiet for at least `quiet`.
    pub fn quiet_for(mut self, quiet: Duration) -> Self {
        self.quiet = self.quiet.max(quiet);
        self
    }

    /// Takes an answer of up to `most` bytes: for one that carries as much as a whole message.
    pub fn taking(mut self, most: u64) -> Self {
        self.takes = most;
        self
    }
}

/// What a web service answered: any status, its refusals included, with what it said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    /// What the body is, as the service said (`application/json; charset=UTF-8`), when it said.
    pub content_type: Option<String>,
    /// How long it asked to be left alone before the next request, when it said (`Retry-After`, in
    /// seconds).
    pub retry_after: Option<Duration>,
    pub body: Vec<u8>,
}

impl Response {
    /// Whether the service did what was asked.
    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

/// What a web service answered a request of an upload it takes in parts ([`Http::upload`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Progress {
    pub response: Response,
    /// Where the upload is taken, once the service opened it (`Location`).
    pub place: Option<String>,
    /// How many of its bytes the service has, from the first on; none when it says it has none
    /// (`Range`).
    pub taken: Option<u64>,
}

impl From<Response> for Progress {
    fn from(response: Response) -> Self {
        Self { response, place: None, taken: None }
    }
}

/// What sends requests to web services: [`Web`], or a stand-in where nothing may go out.
pub trait Http: Send + Sync {
    /// The service's answer to `request`, whatever its status. An error only where nothing came:
    /// no connection, an address that isn't secure, an answer longer than the request takes.
    fn send(&self, request: &Request) -> Result<Response, FetchError>;

    /// The service's answer to `request`, one of an upload it takes in parts, which may break off
    /// and go on: what [`send`](Self::send) gives, with what it says of the upload. That it lacks
    /// some of it yet (308) is an answer like any other, though a redirect elsewhere. A stand-in
    /// that takes no such upload says nothing of one.
    fn upload(&self, request: &Request) -> Result<Progress, FetchError> {
        self.send(request).map(Progress::from)
    }

    /// The service's answer to `request` as it comes, each piece handed to `hear` when it
    /// arrives: the status it answered with, once the answer ended. `hear` says whether to go
    /// on; told no, the rest is not read. An error as for [`send`](Self::send), and where the
    /// answer broke off. A stand-in may hand its whole answer over as one piece, as this does.
    fn listen(&self, request: &Request, hear: &mut dyn FnMut(&[u8]) -> bool) -> Result<u16, FetchError> {
        let response = self.send(request)?;
        hear(&response.body);
        Ok(response.status)
    }

    /// Lets go of the connections kept for the next request, which the way to their services having
    /// closed may have left dead with nothing to say so. Requests under way go on. A stand-in keeps
    /// none.
    fn let_go(&self) {}
}

impl Http for Web {
    fn send(&self, request: &Request) -> Result<Response, FetchError> {
        read(self.ask(request, Taken::Whole)?, request.takes)
    }

    fn upload(&self, request: &Request) -> Result<Progress, FetchError> {
        let answer = self.ask(request, Taken::AsAnUploads)?;
        let place = said(&answer, http::header::LOCATION).map(str::to_owned);
        let taken = said(&answer, http::header::RANGE).and_then(end);
        Ok(Progress { response: read(answer, request.takes)?, place, taken })
    }

    fn listen(&self, request: &Request, hear: &mut dyn FnMut(&[u8]) -> bool) -> Result<u16, FetchError> {
        let mut response = self.ask(request, Taken::AsItComes)?;
        let status = response.status().as_u16();
        hand_over(response.body_mut().with_config().limit(request.takes).reader(), hear)?;
        Ok(status)
    }

    fn let_go(&self) {
        self.renew();
    }
}

/// `answer`, read whole, of at most `most` bytes.
fn read(mut answer: http::Response<Body>, most: u64) -> Result<Response, FetchError> {
    let status = answer.status().as_u16();
    let content_type = said(&answer, http::header::CONTENT_TYPE).map(str::to_owned);
    let retry_after = said(&answer, http::header::RETRY_AFTER).and_then(seconds);
    let refused = status >= 400;
    let body = match whole(answer.body_mut(), most) {
        Ok(body) => body,
        // Turned down is turned down, though the words it came with broke off.
        Err(_) if refused => Vec::new(),
        Err(error) => return Err(error),
    };
    Ok(Response { status, content_type, retry_after, body })
}

/// What the header field `name` of `answer` says, when it is there.
fn said(answer: &http::Response<Body>, name: http::HeaderName) -> Option<&str> {
    answer.headers().get(name).and_then(|value| value.to_str().ok())
}

/// How many bytes a range from the first one comes to: `bytes=0-42`, or `0-42`, is 43.
fn end(range: &str) -> Option<u64> {
    let last = range.trim().trim_start_matches("bytes=").strip_prefix("0-")?;
    last.parse::<u64>().ok()?.checked_add(1)
}

/// The time a header field gives in whole seconds: none where it gives a date, which no service Ore
/// asks does.
pub fn seconds(written: &str) -> Option<Duration> {
    written.trim().parse().ok().map(Duration::from_secs)
}

/// The whole of `answer`, of at most `most` bytes: one its service says is longer isn't read at all,
/// and one it says the length of is read into room for just that.
fn whole(answer: &mut Body, most: u64) -> Result<Vec<u8>, FetchError> {
    let length = answer.content_length().unwrap_or_default();
    if length > most {
        return Err(FetchError::TooLarge);
    }
    let mut whole = Vec::with_capacity(usize::try_from(length).unwrap_or_default());
    let read = answer.with_config().limit(most).reader().read_to_end(&mut whole);
    read.map(|_| whole).map_err(|error| broken_off(error.into()))
}

/// Why an answer that had started ended early. Its service was asked, whatever became of the
/// connection: it answered.
fn broken_off(error: ureq::Error) -> FetchError {
    match error.into() {
        FetchError::Unreachable(why) => FetchError::Unanswered(why),
        error => error,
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
            Err(err) => return Err(broken_off(err.into())),
        }
    }
}

impl Web {
    /// Makes `request`, whose answer is to be `taken` so: the service's answer, its body not yet read.
    fn ask(&self, request: &Request, taken: Taken) -> Result<http::Response<Body>, FetchError> {
        let method = match request.method {
            Method::Get => http::Method::GET,
            Method::Post => http::Method::POST,
            Method::Put => http::Method::PUT,
            Method::Patch => http::Method::PATCH,
            Method::Delete => http::Method::DELETE,
        };
        let agents = self.agents();
        let agent = match route(&request.url)? {
            Route::Secure => agents.api,
            Route::Local => agents.local,
        };
        let mut builder = http::Request::builder().method(method).uri(request.url.as_str());
        for (name, value) in &request.headers {
            builder = builder.header(*name, value.as_str());
        }
        let built = builder.body(&request.body[..]).map_err(|err| FetchError::Unreachable(err.to_string()))?;
        let asked = agent.configure_request(built).timeout_per_read(Some(request.quiet));
        let asked = match taken {
            Taken::Whole => asked,
            Taken::AsAnUploads => asked.max_redirects(0),
            Taken::AsItComes => asked.accept_encoding("identity"),
        };
        Ok(agent.run(asked.build())?)
    }
}

/// How the answer to a request is taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Taken {
    /// Whole, compressed on its way where the service can, from wherever a redirect says.
    Whole,
    /// As [`Whole`](Self::Whole), but that a redirect is the answer itself.
    AsAnUploads,
    /// A piece at a time as it comes: never compressed, for which a service may hold a piece back until
    /// there is more.
    AsItComes,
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
