//! Google, for Gmail and Google Calendar alike: the client Ore is at Google, which people sign in
//! with ([`client`]), and what asking any of its APIs on an account's behalf comes to. Every
//! request carries the account's access token; one the API turns down as no longer good, or as not
//! allowing what was asked when the person has signed in again since, is traded for a new one and
//! the request asked once more. Google says why it turns a request down in one JSON format for all
//! its APIs, which is put in the store's terms ([`ServerError`]) in the words of the API asked
//! ([`Service`]).
//!
//! People choose what of all Ore asks they allow when they sign in. An account signed in before
//! Ore asked for something, or without allowing it, is turned down asking for it: what can't work
//! without it waits for the person to sign in again, and allow it ([`ServerError::SignInRefused`]);
//! what only adds to it, like the calendar's settings, goes without.
//!
//! A request whose answer never came may have been done: asked again, most requests do nothing
//! more, and their failure is the API unavailable for now ([`Google::send`]). A request that does
//! more each time it goes says so instead ([`Google::ask`]).

use std::sync::Arc;

use ore_core::{Secret, ServerError};
use ore_net::{FetchError, Http, Request, Response};
use ore_oauth::{AccessTokens, Client};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::SendError;

/// Google's page people sign in on.
const AUTHORIZE: &str = "https://accounts.google.com/o/oauth2/v2/auth";
/// Where Google trades codes and refresh tokens for access tokens.
const TOKEN: &str = "https://oauth2.googleapis.com/token";
/// Where Google ends a grant.
const REVOKE: &str = "https://oauth2.googleapis.com/revoke";
/// What Ore asks Google to let it do: say who signed in, and by what name; read, send and file
/// their mail (mail deleted from Gmail goes to its Trash, which Gmail empties itself); see and
/// change the events on their calendars, and which calendars are in their list and how they show;
/// see their calendar settings; and see when the people they invite are busy, on the calendars they
/// may see.
const SCOPES: [&str; 8] = [
    "openid",
    "email",
    "profile",
    "https://www.googleapis.com/auth/gmail.modify",
    "https://www.googleapis.com/auth/calendar.events",
    "https://www.googleapis.com/auth/calendar.calendarlist",
    "https://www.googleapis.com/auth/calendar.settings.readonly",
    "https://www.googleapis.com/auth/calendar.events.freebusy",
];

/// What a query's values keep as they are: what an address never needs escaped (RFC 3986 §2.3).
const UNRESERVED: &AsciiSet = &NON_ALPHANUMERIC.remove(b'-').remove(b'.').remove(b'_').remove(b'~');

/// Why Google turns down a request when an account asks too much too fast.
const THROTTLED: [&str; 4] = ["rateLimitExceeded", "userRateLimitExceeded", "dailyLimitExceeded", "quotaExceeded"];

/// Why Google turns down a request the person didn't allow Ore when they signed in.
const NOT_ALLOWED: [&str; 2] = ["insufficientPermissions", "ACCESS_TOKEN_SCOPE_INSUFFICIENT"];

/// The client Ore is at Google, registered there as a desktop app with `id`, and the `secret`
/// Google gave it, when it gave one.
pub fn client(id: String, secret: Option<String>) -> Client {
    Client {
        authorize: AUTHORIZE.to_owned(),
        token: TOKEN.to_owned(),
        revoke: Some(REVOKE.to_owned()),
        id,
        secret,
        scopes: SCOPES.map(str::to_owned).to_vec(),
    }
}

/// One of Google's APIs, as what goes wrong asking it is told.
pub(crate) struct Service {
    /// Its name, as people know it: “Gmail”.
    pub name: &'static str,
    /// What of the account it reaches: “mail”.
    pub reaches: &'static str,
    /// What the person allows Ore to do with it when they sign in: “read and organize this
    /// account’s mail”.
    pub allows: &'static str,
}

/// The way to one of Google's APIs for an account. Each clone asks with the same access token.
#[derive(Clone)]
pub(crate) struct Google {
    http: Arc<dyn Http>,
    tokens: Arc<AccessTokens>,
    service: &'static Service,
}

impl Google {
    pub fn new(http: Arc<dyn Http>, tokens: Arc<AccessTokens>, service: &'static Service) -> Self {
        Self { http, tokens, service }
    }

    /// `request` sent with the account's access token, for a request asked again as safely as once.
    pub fn send(&self, request: Request) -> Result<Response, ServerError> {
        self.ask(request).map_err(asked_again)
    }

    /// `request` sent with the account's access token. One the API turns down in a way a new one
    /// may not be is traded for a new one, and the request sent once more ([`Self::outgrown`]).
    pub fn ask(&self, mut request: Request) -> Result<Response, SendError> {
        let token = self.tokens.token().map_err(SendError::TurnedBack)?;
        let authorization = request.headers.len();
        request.headers.push(("Authorization", bearer(&token)));
        let response = self.http.send(&request).map_err(|error| self.unanswered(error))?;
        if !self.outgrown(&token, &response) {
            return Ok(response);
        }
        request.headers[authorization].1 = bearer(&self.tokens.token().map_err(SendError::TurnedBack)?);
        self.http.send(&request).map_err(|error| self.unanswered(error))
    }

    /// Whether `response` turned `token` down in a way a new one may not be, which is let go: as
    /// no longer good (it ran out early, or was taken back), or as not allowing what was asked
    /// when the person has signed in again since, perhaps allowing it. A request turned down
    /// wasn't done, so sending it once more does it at most once.
    fn outgrown(&self, token: &Secret, response: &Response) -> bool {
        match response.status {
            401 => {
                self.tokens.rejected(token);
                true
            }
            403 => is_not_allowed(&response.body) && self.tokens.renewed_since(token),
            _ => false,
        }
    }

    /// What `response` brought: what the API said when it did as asked, none when it has nothing
    /// there (404).
    pub fn found(&self, response: Response) -> Result<Option<Vec<u8>>, ServerError> {
        match response.status {
            200..=299 => Ok(Some(response.body)),
            404 => Ok(None),
            status => Err(self.refusal(status, &response.body)),
        }
    }

    /// What the API turning a request down with `status` and `body` means for the account.
    pub fn refusal(&self, status: u16, body: &[u8]) -> ServerError {
        let name = self.service.name;
        let said = reasons(body);
        let message = said.as_ref().map(|said| said.message.trim()).filter(|message| !message.is_empty());
        let why = |otherwise: String| message.map_or(otherwise, str::to_owned);
        match status {
            401 => ServerError::SignInRefused(format!(
                "Google no longer lets Ore reach this account’s {}.",
                self.service.reaches
            )),
            _ if is_throttled(status, body) => {
                ServerError::RateLimited(format!("{name} asked Ore to slow down for a while."))
            }
            // The person didn't allow Ore all it asked for when they signed in.
            403 if is_not_allowed(body) => ServerError::SignInRefused(format!(
                "Google didn’t let Ore {}: sign in again, and allow it.",
                self.service.allows
            )),
            500.. => ServerError::Unavailable(why(format!("{name} isn’t answering right now ({status})."))),
            _ => ServerError::Refused(why(format!("{name} answered {status}."))),
        }
    }

    /// What no answer from the API means: not asked, unavailable for now; asked, with the answer
    /// lost on the way, uncertain; answered at a length Ore won't read, refused.
    fn unanswered(&self, error: FetchError) -> SendError {
        let name = self.service.name;
        match error {
            FetchError::TooLarge => {
                SendError::TurnedBack(ServerError::Refused(format!("{name}’s answer is larger than Ore reads.")))
            }
            FetchError::Unanswered(why) => SendError::Uncertain(format!("{name}’s answer never came: {why}")),
            error => SendError::TurnedBack(ServerError::Unavailable(error.to_string())),
        }
    }
}

/// `body`, JSON `service` answered, read as `T`.
pub(crate) fn read<T: DeserializeOwned>(service: &Service, body: &[u8]) -> Result<T, ServerError> {
    serde_json::from_slice(body)
        .map_err(|_| ServerError::Garbled(format!("{} answered in a way Ore couldn’t read.", service.name)))
}

/// What a query with `pairs` adds to a path: none for none.
pub(crate) fn query(pairs: &[(&str, &str)]) -> String {
    let pairs: Vec<String> =
        pairs.iter().map(|(name, value)| format!("{name}={}", utf8_percent_encode(value, UNRESERVED))).collect();
    if pairs.is_empty() { String::new() } else { format!("?{}", pairs.join("&")) }
}

/// `segment` of a path, escaped: an id Google gives may hold `@`, `#` or `/`.
pub(crate) fn segment(segment: &str) -> String {
    utf8_percent_encode(segment, UNRESERVED).to_string()
}

/// What a request comes to where asking it again does no more than asking once: one that may have
/// been done is asked again later, the API being unavailable for now.
pub(crate) fn asked_again(error: SendError) -> ServerError {
    match error {
        SendError::TurnedBack(error) => error,
        SendError::Uncertain(why) => ServerError::Unavailable(why),
    }
}

/// Whether Google turned a request down, by what its `body` says, as one the person didn't allow
/// Ore when they signed in.
pub(crate) fn is_not_allowed(body: &[u8]) -> bool {
    reasons(body).is_some_and(|said| said.has_any(&NOT_ALLOWED))
}

/// Whether Google turned a request down with `status` and `body` for an account asking too much
/// too fast.
pub(crate) fn is_throttled(status: u16, body: &[u8]) -> bool {
    status == 429 || status == 403 && reasons(body).is_some_and(|said| said.has_any(&THROTTLED))
}

/// Why Google turned a request down, by what `body` says; none when it said nothing Ore reads.
pub(crate) fn reasons(body: &[u8]) -> Option<Said> {
    serde_json::from_slice::<Refusal>(body).ok().map(|refusal| refusal.error)
}

fn bearer(token: &Secret) -> String {
    format!("Bearer {}", token.expose())
}

/// How Google says why it turned a request down (Google's JSON error format).
#[derive(Deserialize)]
struct Refusal {
    error: Said,
}

#[derive(Deserialize)]
pub(crate) struct Said {
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    errors: Vec<Reason>,
    /// Where newer APIs give their reasons.
    #[serde(default)]
    details: Vec<Reason>,
}

impl Said {
    /// Whether one of the reasons given is among `reasons`.
    pub fn has_any(&self, reasons: &[&str]) -> bool {
        self.errors.iter().chain(&self.details).any(|given| reasons.contains(&given.reason.as_str()))
    }
}

#[derive(Deserialize)]
struct Reason {
    #[serde(default)]
    reason: String,
}

#[cfg(test)]
pub(crate) mod testing;
#[cfg(test)]
mod tests;
