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
//! Each API gives each person's account a quota, so many units a minute: every request of the
//! account's spends its cost from the one allowance all of them share, waiting for room when there
//! is none ([`quota`](crate::quota)). One the API turns down for asking too much all the same is
//! asked again once the account may, a few times, before the account stops for a while
//! ([`ServerError::RateLimited`]).
//!
//! A failure that says nothing of the request itself stops everything, and only what the API says of
//! the request refuses it: each change refused is undone here, so taking a proxy's page, or an
//! administrator's no, for the API refusing it would undo all the person did. A page is no answer of
//! an API's, whatever its status, and nothing it was given in place of was done.
//!
//! A request whose answer never came may have been done: asked again, most requests do nothing
//! more, and their failure is the API unavailable for now ([`Google::send`]). A request that does
//! more each time it goes says so instead ([`Google::ask`]).

use std::sync::Arc;

use ore_core::{Secret, ServerError};
use ore_net::{FetchError, Http, Request, Response, TAKING_IN};
use ore_oauth::{AccessTokens, Client};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::SendError;
use crate::quota::{Budget, Priority, Quota, Sent, TRIES, Timer, Units};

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

/// Why Google turns down all a client asks of an account, whatever it is: the account's
/// administrator lets no such app in, or the client isn't one of the API's.
const SHUT_OUT: [&str; 3] = ["domainPolicy", "accessNotConfigured", "SERVICE_DISABLED"];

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
    /// What Ore spends of the quota it gives each account.
    pub budget: Budget,
}

/// The way to one of Google's APIs for an account. Each clone asks with the same access token, and
/// spends from the same allowance of the API's quota.
#[derive(Clone)]
pub(crate) struct Google {
    http: Arc<dyn Http>,
    tokens: Arc<AccessTokens>,
    service: &'static Service,
    quota: Quota,
    /// Whom what is asked through it is for.
    priority: Priority,
}

impl Google {
    /// The way to `service` for the account whose access tokens `tokens` hands out, keeping to its
    /// quota by `timer`.
    pub fn new(
        http: Arc<dyn Http>,
        tokens: Arc<AccessTokens>,
        service: &'static Service,
        timer: Arc<dyn Timer>,
    ) -> Self {
        Self { http, tokens, service, quota: Quota::new(service.budget, timer), priority: Priority::Person }
    }

    /// The same way, for what Ore reads on its own: it leaves the person room, and goes after what
    /// they ask.
    pub fn in_background(&self) -> Self {
        Self { priority: Priority::Background, ..self.clone() }
    }

    /// `request`, costing `units` of the quota, sent with the account's access token, for a request
    /// asked again as safely as once.
    pub fn send(&self, request: Request, units: Units) -> Result<Response, ServerError> {
        self.answer(request, units).map_err(asked_again)
    }

    /// `request`, costing `units` of the quota, sent with the account's access token once the
    /// quota has room for it. One the API turns down in a way a new token may not be is sent once
    /// more with a new one ([`Self::outgrown`]); one it turns down for asking too much, again once
    /// the account may, up to [`TRIES`] times in all. Either was turned down, so wasn't done: sent
    /// again, it is done at most once. It waits longer for its answer than one asked again as safely
    /// ([`TAKING_IN`]): given up on, whether it was done would be in doubt.
    pub fn ask(&self, request: Request, units: Units) -> Result<Response, SendError> {
        self.answer(request.quiet_for(TAKING_IN), units)
    }

    /// What the API answers `request`, costing `units` of the quota, as [`Self::ask`] says.
    fn answer(&self, request: Request, units: Units) -> Result<Response, SendError> {
        let (response, sent) = self.ask_when(request, units)?;
        if !is_throttled(response.status, &response.body) {
            self.quota.taken(sent);
        }
        Ok(response)
    }

    /// As [`Self::send`], with when the request went, for one that asks for many: it is left to
    /// the caller to tell the quota how the API took what was asked in it ([`Self::taken`],
    /// [`Self::throttled`]).
    pub fn send_when(&self, request: Request, units: Units) -> Result<(Response, Sent), ServerError> {
        self.ask_when(request, units).map_err(asked_again)
    }

    /// The API took what was asked in a request that went at `sent`.
    pub fn taken(&self, sent: Sent) {
        self.quota.taken(sent);
    }

    /// The API turned down for asking too much what was asked in a request that went at `sent`,
    /// though it took the request: every request of the account waits a while.
    pub fn throttled(&self, sent: Sent) {
        self.quota.throttled(sent);
    }

    /// As [`Self::ask`], with when the request went, the quota told of the API turning it down for
    /// asking too much, and of nothing else.
    fn ask_when(&self, mut request: Request, units: Units) -> Result<(Response, Sent), SendError> {
        let authorization = request.headers.len();
        request.headers.push(("Authorization", String::new()));
        for _ in 1..TRIES {
            let (response, sent) = self.exchange(&mut request, authorization, units)?;
            if !is_throttled(response.status, &response.body) {
                return Ok((response, sent));
            }
        }
        self.exchange(&mut request, authorization, units)
    }

    /// `request` sent once with the account's access token in its header at `authorization`; once
    /// more with a new one when the API turned the token down in a way a new one may not be.
    fn exchange(
        &self,
        request: &mut Request,
        authorization: usize,
        units: Units,
    ) -> Result<(Response, Sent), SendError> {
        let token = self.tokens.token().map_err(SendError::TurnedBack)?;
        request.headers[authorization].1 = bearer(&token);
        let (response, sent) = self.spend(request, units)?;
        if !self.outgrown(&token, &response) {
            return Ok((response, sent));
        }
        request.headers[authorization].1 = bearer(&self.tokens.token().map_err(SendError::TurnedBack)?);
        self.spend(request, units)
    }

    /// `request` sent once the quota has room for `units`, the quota told if the API turned it
    /// down for asking too much. A page in the API's place is no answer: it wasn't asked.
    fn spend(&self, request: &Request, units: Units) -> Result<(Response, Sent), SendError> {
        let sent = self.quota.spend(units, self.priority);
        let response = self.http.send(request).map_err(|error| self.unanswered(error))?;
        if is_page(&response) {
            return Err(SendError::TurnedBack(ServerError::Unavailable(format!(
                "Something on the way to {} answered in its place: your network may want you to sign in to it.",
                self.service.name
            ))));
        }
        if is_throttled(response.status, &response.body) {
            self.quota.throttled(sent);
        }
        Ok((response, sent))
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

    /// What the API turning a request down with `status` and `body` means for the account: the
    /// request refused only where the API says so of it, in words Ore reads, or where it is too
    /// large to ever be taken.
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
            403 if said.as_ref().is_some_and(|said| said.has_any(&SHUT_OUT)) => {
                ServerError::SignInRefused(why(format!("{name} doesn’t let Ore in to this account.")))
            }
            413 => ServerError::Refused(why(format!("{name} takes nothing so large."))),
            408 | 500.. => ServerError::Unavailable(why(format!("{name} isn’t answering right now ({status})."))),
            _ if said.is_some() => ServerError::Refused(why(format!("{name} answered {status}."))),
            _ => ServerError::Unavailable(format!("{name} answered {status}, and didn’t say why.")),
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

/// Whether `response` is a page for a person to look at, which none of Google's APIs answers with: a
/// proxy's, or one of a network that wants signing in to. The pages Google's own servers put before
/// the APIs do give, down, busy, or given more than they take (5xx, 429, 413), mean what they say.
/// What says it is JSON is the API's, whether or not Ore can read it.
fn is_page(response: &Response) -> bool {
    if matches!(response.status, 413 | 429 | 500..) {
        return false;
    }
    match &response.content_type {
        Some(kind) => kind.trim_start().to_ascii_lowercase().starts_with("text/html"),
        None => response.body.trim_ascii_start().starts_with(b"<"),
    }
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
