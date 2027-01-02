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
//! proxy. A picture is given up after [`TIMEOUT`] and read up to [`MAX_PICTURE`] bytes. What goes
//! to an API and what it answers can carry a whole message, which takes a slow connection as long
//! as it takes: it is given up only once the connection stands still ([`STUCK`]) or the service has
//! kept quiet for longer than was asked ([`Request::quiet`]). An answer is read up to what the
//! request takes of it ([`Request::takes`]). A request tells the server as little as it can: no
//! cookies, no referrer, and the most common user agent rather than Ore and its version.

#![forbid(unsafe_code)]

mod http;
mod reaching;
pub mod stream;
#[cfg(test)]
mod testing;

pub use http::{ANSWER, Http, KEPT, Method, Progress, QUIET, Request, Response, STUCK, TAKING_IN, THINKING, seconds};

use std::fmt;
use std::sync::{PoisonError, RwLock};
use std::time::Duration;

use ureq::tls::{RootCerts, TlsConfig};
use ureq::{Agent, Body};

use reaching::NotAsked;

/// The longest a request takes, from connecting to its last byte.
pub const TIMEOUT: Duration = Duration::from_secs(30);

/// The most bytes a picture has; a larger one isn't read.
pub const MAX_PICTURE: u64 = 8 * 1024 * 1024;

/// The longest a request waits for its connection.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// The most redirects a request follows.
const MAX_REDIRECTS: u32 = 5;

/// How much of what goes and comes a connection holds at a time, in each of the two buffers it has each way:
/// room for a TLS record of 16 KB and the start of the next, and for the longest header an answer has. ureq's
/// own four times as much is held by each connection kept, which mostly has nothing to hold.
const BUFFER: usize = 32 * 1024;

/// What nearly every browser's user agent starts with: it says nothing about the app or its
/// version to the people who sent the picture.
const USER_AGENT: &str = "Mozilla/5.0";

/// [`USER_AGENT`], for a service: Google compresses an answer only for who says here too that it takes one
/// (<https://developers.google.com/workspace/gmail/api/guides/performance#gzip>).
const TAKES_GZIP: &str = "Mozilla/5.0 (gzip)";

/// The formats Ore draws, so a server that has several sends one of these.
const ACCEPT_PICTURES: &str = "image/webp,image/png,image/jpeg,image/gif,image/svg+xml,image/*;q=0.8";

/// What fetches from the web: [`Web`], or a stand-in where nothing may go out.
pub trait Fetch: Send + Sync {
    /// The bytes of the picture at `url`.
    fn picture(&self, url: &str) -> Result<Vec<u8>, FetchError>;
}

/// The web, through agents that keep and reuse their connections, until those are let go
/// ([`Http::let_go`]). Making one does no work: it reads the system's certificates when it first
/// makes a request.
pub struct Web {
    agents: RwLock<Agents>,
}

/// What requests go through: one agent for pictures, one for APIs, and one for APIs on this
/// computer. Each clone shares their connections.
#[derive(Clone)]
struct Agents {
    pictures: Agent,
    api: Agent,
    local: Agent,
}

impl Agents {
    fn new() -> Self {
        let tls = TlsConfig::builder()
            .root_certs(RootCerts::PlatformVerifier)
            .unversioned_rustls_crypto_provider(stream::cryptography())
            .build();
        let base = || {
            Agent::config_builder()
                .https_only(true)
                .tls_config(tls.clone())
                .timeout_connect(Some(CONNECT_TIMEOUT))
                .max_redirects(MAX_REDIRECTS)
                .input_buffer_size(BUFFER)
                .output_buffer_size(BUFFER)
                .user_agent(USER_AGENT)
        };
        let pictures = base().timeout_global(Some(TIMEOUT)).build();
        // An API's refusal is an answer to read, not a failure: its body says why. How long it may
        // keep quiet each request says.
        let service = || {
            let asking = base().user_agent(TAKES_GZIP).max_idle_age(KEPT);
            asking.timeout_per_write(Some(STUCK)).http_status_as_error(false)
        };
        let api = service().build();
        // Plain http, so only to this computer: no redirect may take it elsewhere, and no proxy
        // may carry it.
        let local = service().https_only(false).proxy(None).max_redirects(0).build();
        Self { pictures: reaching::agent(pictures), api: reaching::agent(api), local: reaching::agent(local) }
    }
}

impl Web {
    pub fn new() -> Self {
        Self { agents: RwLock::new(Agents::new()) }
    }

    /// What a request goes through now.
    fn agents(&self) -> Agents {
        self.agents.read().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Has requests from now on go through agents that hold no connection yet. Those the ones before
    /// kept go with them, each under way once it is answered.
    fn renew(&self) {
        *self.agents.write().unwrap_or_else(PoisonError::into_inner) = Agents::new();
    }
}

impl Default for Web {
    fn default() -> Self {
        Self::new()
    }
}

impl Fetch for Web {
    fn picture(&self, url: &str) -> Result<Vec<u8>, FetchError> {
        let mut response = self.agents().pictures.get(url).header("Accept", ACCEPT_PICTURES).call()?;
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
    /// More than [`MAX_PICTURE`] bytes of a picture, or than the request took of an API's answer
    /// ([`Request::takes`]).
    TooLarge,
    /// Not asked: no such server, no connection to it, an untrusted one, or one that broke before the
    /// request had gone whole. Says why.
    Unreachable(String),
    /// No answer: the connection broke, or was too slow, once the request had gone, so the server may
    /// have had it, whole. A request that does something the server doesn't do twice as once (sending
    /// a message) may have done it. Says why.
    Unanswered(String),
}

impl FetchError {
    /// What to tell the person, who knows what Ore asked as `service`, in a sentence.
    pub fn told(&self, service: &str) -> String {
        match self {
            Self::NotSecure => format!("Ore couldn’t reach {service} over a private connection."),
            Self::Status(status) => format!("{service} answered {status}."),
            Self::TooLarge => format!("{service}’s answer is larger than Ore reads."),
            Self::Unreachable(why) => format!("Ore couldn’t reach {service}: {why}."),
            Self::Unanswered(why) => format!("{service}’s answer never came: {why}."),
        }
    }
}

impl From<ureq::Error> for FetchError {
    fn from(err: ureq::Error) -> Self {
        match err {
            ureq::Error::RequireHttpsOnly(_) => Self::NotSecure,
            ureq::Error::StatusCode(status) => Self::Status(status),
            ureq::Error::BodyExceedsLimit(_) => Self::TooLarge,
            ureq::Error::Other(why) if why.is::<NotAsked>() => Self::Unreachable(why.to_string()),
            err if was_not_asked(&err) => Self::Unreachable(why(&err)),
            err => Self::Unanswered(why(&err)),
        }
    }
}

/// Why a request failed, in what words `err` has for a person: the system's or TLS's own, where it only
/// names whose they are before them.
fn why(err: &ureq::Error) -> String {
    match err {
        ureq::Error::Io(err) => err.to_string(),
        ureq::Error::Rustls(err) => err.to_string(),
        ureq::Error::Timeout(_) => "it took too long".to_owned(),
        err => err.to_string(),
    }
}

/// Whether `err`, no failure of the way there ([`NotAsked`]), stopped a request before the server it
/// names could do anything with it: the request couldn't be made, or the server only said to ask
/// elsewhere. Any other, the connection broken or standing still, may have come after the server
/// had the request.
fn was_not_asked(err: &ureq::Error) -> bool {
    matches!(
        err,
        ureq::Error::BadUri(_)
            | ureq::Error::Http(_)
            | ureq::Error::ConnectionFailed
            | ureq::Error::TlsRequired
            | ureq::Error::RedirectFailed
            | ureq::Error::TooManyRedirects
    )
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
