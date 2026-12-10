//! Ore's connections: its requests to the web and its connections to mail servers ([`stream`]).
//!
//! The web gives the pictures a message shows from the web, fetched once the person allows it
//! ([`Fetch`]), and answers the web services an account is kept on: their APIs and their sign-in
//! servers ([`Http`]).
//!
//! A request goes only to an `https:` address, its redirects included, and the server's
//! certificate is checked the way the system checks a browser's. The one exception is an API on
//! this computer itself (a model the person runs here), which may be plain `http:`: nothing
//! between Ore and it can read what goes, and it is never redirected elsewhere or sent through a
//! proxy. A picture is given up after
//! [`TIMEOUT`] and read up to [`MAX_PICTURE`] bytes; an API's answer, which can carry a whole
//! message, after [`API_TIMEOUT`] and up to [`MAX_ANSWER`]. A request tells the server as little as
//! it can: no cookies, no referrer, and the most common user agent rather than Ore and its version.

#![forbid(unsafe_code)]

mod http;
pub mod stream;

pub use http::{API_TIMEOUT, Http, MAX_ANSWER, Method, Request, Response};

use std::fmt;
use std::time::Duration;

use ureq::tls::{RootCerts, TlsConfig};
use ureq::{Agent, Body};

/// The longest a request takes, from connecting to its last byte.
pub const TIMEOUT: Duration = Duration::from_secs(30);

/// The most bytes a picture has; a larger one isn't read.
pub const MAX_PICTURE: u64 = 8 * 1024 * 1024;

/// The longest a request waits for its connection.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// The most redirects a request follows.
const MAX_REDIRECTS: u32 = 5;

/// What nearly every browser's user agent starts with: it says nothing about the app or its
/// version to the people who sent the picture.
const USER_AGENT: &str = "Mozilla/5.0";

/// The formats Ore draws, so a server that has several sends one of these.
const ACCEPT_PICTURES: &str = "image/webp,image/png,image/jpeg,image/gif,image/svg+xml,image/*;q=0.8";

/// What fetches from the web: [`Web`], or a stand-in where nothing may go out.
pub trait Fetch: Send + Sync {
    /// The bytes of the picture at `url`.
    fn picture(&self, url: &str) -> Result<Vec<u8>, FetchError>;
}

/// The web, through agents that keep and reuse their connections: one for pictures, one for APIs,
/// and one for APIs on this computer. Making one does no work: it reads the system's certificates
/// when it first makes a request.
pub struct Web {
    agent: Agent,
    api: Agent,
    local: Agent,
}

impl Web {
    pub fn new() -> Self {
        let tls = TlsConfig::builder().root_certs(RootCerts::PlatformVerifier).build();
        let base = || {
            Agent::config_builder()
                .https_only(true)
                .tls_config(tls.clone())
                .timeout_connect(Some(CONNECT_TIMEOUT))
                .max_redirects(MAX_REDIRECTS)
                .user_agent(USER_AGENT)
        };
        let pictures = base().timeout_global(Some(TIMEOUT)).build();
        // An API's refusal is an answer to read, not a failure: its body says why.
        let api = base().timeout_global(Some(API_TIMEOUT)).http_status_as_error(false).build();
        // Plain http, so only to this computer: no redirect may take it elsewhere, and no proxy
        // may carry it.
        let local = base()
            .https_only(false)
            .proxy(None)
            .max_redirects(0)
            .timeout_global(Some(API_TIMEOUT))
            .http_status_as_error(false)
            .build();
        Self { agent: pictures.new_agent(), api: api.new_agent(), local: local.new_agent() }
    }
}

impl Default for Web {
    fn default() -> Self {
        Self::new()
    }
}

impl Fetch for Web {
    fn picture(&self, url: &str) -> Result<Vec<u8>, FetchError> {
        let mut response = self.agent.get(url).header("Accept", ACCEPT_PICTURES).call()?;
        read_picture(response.body_mut())
    }
}

/// A picture's bytes, unless there are more than [`MAX_PICTURE`]: a size the server declares is
/// turned away before a byte is read, and an undeclared one stops being read at the limit.
fn read_picture(body: &mut Body) -> Result<Vec<u8>, FetchError> {
    if body.content_length().is_some_and(|length| length > MAX_PICTURE) {
        return Err(FetchError::TooLarge);
    }
    Ok(body.with_config().limit(MAX_PICTURE).read_to_vec()?)
}

/// Why a request brought nothing back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FetchError {
    /// Not at an `https:` address (or a plain `http:` one on this computer, for an API), or
    /// redirected away from one: Ore doesn't ask over a connection anyone along the way can read.
    NotSecure,
    /// The server answered with this status instead.
    Status(u16),
    /// More than [`MAX_PICTURE`] bytes of a picture, or [`MAX_ANSWER`] of an API's answer.
    TooLarge,
    /// Not asked: no such server, no connection to it, or an untrusted one. Says why, for a log.
    Unreachable(String),
    /// No answer: the connection broke, or was too slow, once made, so the server may have had the
    /// request, whole. A request that does something the server doesn't do twice as once (sending a
    /// message) may have done it. Says why, for a log.
    Unanswered(String),
}

impl From<ureq::Error> for FetchError {
    fn from(err: ureq::Error) -> Self {
        match err {
            ureq::Error::RequireHttpsOnly(_) => Self::NotSecure,
            ureq::Error::StatusCode(status) => Self::Status(status),
            ureq::Error::BodyExceedsLimit(_) => Self::TooLarge,
            err if before_asking(&err) => Self::Unreachable(err.to_string()),
            err => Self::Unanswered(err.to_string()),
        }
    }
}

/// Whether `err` stopped a request before any of it went: the server's name not found, a
/// connection not made or not trusted, or an address that is no address. Any other failure, the
/// connection broken or too slow once made, may have come after the server had the request.
fn before_asking(err: &ureq::Error) -> bool {
    use std::io::ErrorKind;
    match err {
        ureq::Error::Io(io) => matches!(
            io.kind(),
            ErrorKind::ConnectionRefused
                | ErrorKind::NetworkUnreachable
                | ErrorKind::HostUnreachable
                | ErrorKind::NetworkDown
                | ErrorKind::AddrNotAvailable
        ),
        ureq::Error::Timeout(timeout) => matches!(timeout, ureq::Timeout::Resolve | ureq::Timeout::Connect),
        ureq::Error::Protocol(_) => false,
        // Making the request, finding the server and trusting it all come before it goes.
        _ => true,
    }
}

impl fmt::Display for FetchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotSecure => f.write_str("not a secure (https) address"),
            Self::Status(status) => write!(f, "the server answered {status}"),
            Self::TooLarge => f.write_str("larger than Ore reads from the web"),
            Self::Unreachable(why) => write!(f, "couldn't reach the server: {why}"),
            Self::Unanswered(why) => write!(f, "the server's answer never came: {why}"),
        }
    }
}

impl std::error::Error for FetchError {}

#[cfg(test)]
mod tests;
