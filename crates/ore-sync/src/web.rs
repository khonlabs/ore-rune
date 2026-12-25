//! Asking a web API on an account's behalf, Google's and Microsoft's alike: how a request's address
//! is written, and what comes back that says nothing of what was asked.
//!
//! A failure that says nothing of the request itself stops everything, and only what the API says of
//! the request refuses it: each change refused is undone here, so taking a proxy's page, or an
//! administrator's no, for the API refusing it would undo all the person did. A page is no answer of
//! an API's, whatever its status ([`is_page`]), and nothing it was given in place of was done.

use ore_core::{Secret, ServerError};
use ore_net::{FetchError, Request, Response};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde::Deserialize;

use crate::SendError;
use crate::session::LONGEST_SOURCE;

/// What a path segment or a query's value keeps as it is: what an address never needs escaped (RFC
/// 3986 §2.3). A `+` in a search stays a `+`.
const UNRESERVED: &AsciiSet = &NON_ALPHANUMERIC.remove(b'-').remove(b'.').remove(b'_').remove(b'~');

/// What a query with `pairs` adds to a path: none for none.
pub(crate) fn query(pairs: &[(&str, &str)]) -> String {
    let pairs: Vec<String> =
        pairs.iter().map(|(name, value)| format!("{name}={}", utf8_percent_encode(value, UNRESERVED))).collect();
    if pairs.is_empty() { String::new() } else { format!("?{}", pairs.join("&")) }
}

/// `segment` of a path, escaped: an id a service gives may hold `@`, `#` or `/`.
pub(crate) fn segment(segment: &str) -> String {
    utf8_percent_encode(segment, UNRESERVED).to_string()
}

/// What a request's `Authorization` says to be let in with `token`.
pub(crate) fn bearer(token: &Secret) -> String {
    format!("Bearer {}", token.expose())
}

/// `body`, JSON `service` answered, read as `T`.
pub(crate) fn read<'a, T: Deserialize<'a>>(service: &str, body: &'a [u8]) -> Result<T, ServerError> {
    serde_json::from_slice(body)
        .map_err(|_| ServerError::Garbled(format!("{service} answered in a way Ore couldn’t read.")))
}

/// What `response`, as it came to a request to `service`, brings: a page in the API's place is no
/// answer, and the API wasn't asked.
pub(crate) fn answered(service: &str, response: Response) -> Result<Response, SendError> {
    if !is_page(&response) {
        return Ok(response);
    }
    Err(SendError::TurnedBack(ServerError::Unavailable(format!(
        "Something on the way to {service} answered in its place: your network may want you to sign in to it."
    ))))
}

/// Whether `response` is a page for a person to look at, which no API answers with: a proxy's, or
/// one of a network that wants signing in to. The pages a service's own servers put before its APIs
/// do give, down, busy, or given more than they take (5xx, 429, 413), mean what they say. What says
/// it is JSON is the API's, whether or not Ore can read it. An answer with nothing to say (204) holds
/// no page, though Google's servers call it one.
fn is_page(response: &Response) -> bool {
    if matches!(response.status, 204 | 413 | 429 | 500..) {
        return false;
    }
    match &response.content_type {
        Some(kind) => kind.trim_start().to_ascii_lowercase().starts_with("text/html"),
        None => response.body.trim_ascii_start().starts_with(b"<"),
    }
}

/// What no answer from `service` to `request` means: not asked, unavailable for now; asked, with the
/// answer lost on the way, uncertain; answered at a length Ore won't read, refused.
pub(crate) fn unanswered(service: &str, request: &Request, error: FetchError) -> SendError {
    match error {
        FetchError::TooLarge => SendError::TurnedBack(too_long(service, request)),
        FetchError::Unanswered(why) => SendError::Uncertain(format!("{service}’s answer never came: {why}")),
        error => SendError::TurnedBack(ServerError::Unavailable(error.to_string())),
    }
}

/// Why the answer `service` gave `request` wasn't read: it is longer than the request takes, which
/// is as long as a message gets only where it asks for one whole.
fn too_long(service: &str, request: &Request) -> ServerError {
    ServerError::Refused(if request.takes >= LONGEST_SOURCE {
        "It’s larger than Ore reads.".to_owned()
    } else {
        format!("{service}’s answer is larger than Ore reads.")
    })
}

/// What a request comes to where asking it again does no more than asking once: one that may have
/// been done is asked again later, its service being unavailable for now.
pub(crate) fn asked_again(error: SendError) -> ServerError {
    match error {
        SendError::TurnedBack(error) => error,
        SendError::Uncertain(why) => ServerError::Unavailable(why),
    }
}

#[cfg(test)]
pub(crate) mod testing;
