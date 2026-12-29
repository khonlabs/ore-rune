//! Google, for Gmail and Google Calendar alike: the client Ore is at Google, which people sign in
//! with ([`client`]), and what asking any of its APIs on an account's behalf comes to. Every
//! request carries the account's access token; one the API turns down as no longer good, or as not
//! allowing what was asked when the person has signed in again since, is traded for a new one and
//! the request asked once more. Google says why it turns a request down in one JSON format for all
//! its APIs, which is put in the store's terms ([`ServerError`]) in the words of the API asked
//! ([`Service`]).
//!
//! People choose what of all Ore asks they allow when they sign in, and a sign-in that doesn't let
//! Ore at their mail is none. An account signed in before Ore asked for something else, or without
//! allowing it, is turned down asking for it: what can't work without it waits for the person to
//! sign in again, and allow it ([`ServerError::SignInRefused`]); what only adds to it, like the
//! calendar's settings, goes without.
//!
//! Each API gives each person's account a quota, so many units a minute: every request of the
//! account's spends its cost from the one allowance all of them share, waiting for room when there
//! is none ([`quota`](crate::quota)). One the API turns down for asking too much all the same is
//! asked again once the account may, a few times, before the account stops for a while
//! ([`ServerError::RateLimited`]): at once, where the API says it may for longer than anyone waits.
//! Too much mail sent holds back nothing but mail ([`Limit::Sending`]).
//!
//! A request whose answer never came may have been done: asked again, most requests do nothing
//! more, and their failure is the API unavailable for now ([`Google::send`]). A request that does
//! more each time it goes, a message to send, goes in an upload that can be asked what became of it
//! ([`Google::upload`]). An answer that isn't the API's says nothing of the request
//! ([`web`]).

pub(crate) mod batch;
mod refusals;

use std::sync::Arc;
use std::time::Duration;

use jiff::Timestamp;
use ore_core::{Secret, ServerError};
use ore_net::{Http, Progress, Request, Response, TAKING_IN};
use ore_oauth::{AccessTokens, Client};
use serde::Deserialize;

use crate::SendError;
use crate::quota::{Budget, Priority, Quota, Sent, TRIES, Timer, Units};
use crate::web::{self, bearer};
pub(crate) use crate::web::{asked_again, query, segment};
use refusals::Said;
pub(crate) use refusals::{Limit, is_not_allowed, limit, reasons};

/// Google's page people sign in on.
const AUTHORIZE: &str = "https://accounts.google.com/o/oauth2/v2/auth";
/// Where Google trades codes and refresh tokens for access tokens.
const TOKEN: &str = "https://oauth2.googleapis.com/token";
/// Where Google ends a grant.
const REVOKE: &str = "https://oauth2.googleapis.com/revoke";
/// What lets Ore read, send and file the person's mail.
const MAIL_SCOPE: &str = "https://www.googleapis.com/auth/gmail.modify";
/// What Ore asks Google to let it do: say who signed in, and by what name; read, send and file
/// their mail (mail deleted from Gmail goes to its Trash, which Gmail empties itself); see and
/// change the events on their calendars, and which calendars are in their list and how they show;
/// see their calendar settings; and see when the people they invite are busy, on the calendars they
/// may see.
const SCOPES: [&str; 8] = [
    "openid",
    "email",
    "profile",
    MAIL_SCOPE,
    "https://www.googleapis.com/auth/calendar.events",
    "https://www.googleapis.com/auth/calendar.calendarlist",
    "https://www.googleapis.com/auth/calendar.settings.readonly",
    "https://www.googleapis.com/auth/calendar.events.freebusy",
];

/// The longest an account's requests are held back at Google's word before one tries it again: when
/// they may go is told by the clock of Google's, which this computer's may be far from.
const LONGEST_ASKED: Duration = Duration::from_secs(10 * 60);

/// The client Ore is at Google, registered there as a desktop app with `id`, and the `secret`
/// Google gave it, when it gave one.
pub fn client(id: String, secret: Option<String>) -> Client {
    Client {
        service: "Google",
        authorize: AUTHORIZE.to_owned(),
        token: TOKEN.to_owned(),
        revoke: Some(REVOKE.to_owned()),
        id,
        secret,
        scopes: SCOPES.map(str::to_owned).to_vec(),
        mail_scope: Some(MAIL_SCOPE.to_owned()),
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
    /// Where it answers.
    pub host: &'static str,
    /// Where on its host a batch of requests goes ([`batch`]).
    pub batch: &'static str,
}

/// How a request goes to an API.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    /// On its own, its answer all there is to it.
    Alone,
    /// As one of an upload the API takes in parts, its answer saying how far that has come.
    InParts,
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
        self.answer(request, units, Way::Alone).map(|answer| answer.response).map_err(asked_again)
    }

    /// `request`, costing `units` of the quota, one of an upload the API takes in parts, sent with the
    /// account's access token, with what the API says of the upload. It waits longer for its answer
    /// than one asked again as safely ([`TAKING_IN`]): given up on, whether it was done would be in
    /// doubt.
    pub fn upload(&self, request: Request, units: Units) -> Result<Progress, SendError> {
        self.answer(request.quiet_for(TAKING_IN), units, Way::InParts)
    }

    /// What time it is, by the clock the account's access tokens run out by.
    pub fn now(&self) -> Timestamp {
        self.tokens.now()
    }

    /// Waits `how_long` on the thread that asks, by the timer the quota keeps time by.
    pub fn wait(&self, how_long: Duration) {
        self.quota.wait(how_long);
    }

    /// What the API answers `request`, costing `units` of the quota, sent with the account's access
    /// token once the quota has room for it. One the API turns down in a way a new token may not be is
    /// sent once more with a new one ([`Self::outgrown`]); one it turns down for asking too much, again
    /// once the account may, up to [`TRIES`] times in all. Either was turned down, so wasn't done: sent
    /// again, it is done at most once.
    fn answer(&self, request: Request, units: Units, way: Way) -> Result<Progress, SendError> {
        let (answer, sent) = self.ask_when(request, units, way)?;
        if limit(answer.response.status, &answer.response.body).is_none() {
            self.quota.taken(sent);
        }
        Ok(answer)
    }

    /// As [`Self::send`], with when the request went, for one that asks for many: it is left to
    /// the caller to tell the quota how the API took what was asked in it ([`Self::taken`],
    /// [`Self::throttled`]).
    pub fn send_when(&self, request: Request, units: Units) -> Result<(Response, Sent), ServerError> {
        let (answer, sent) = self.ask_when(request, units, Way::Alone).map_err(asked_again)?;
        Ok((answer.response, sent))
    }

    /// The API took what was asked in a request that went at `sent`.
    pub fn taken(&self, sent: Sent) {
        self.quota.taken(sent);
    }

    /// The API turned down for asking too much what was asked in a request that went at `sent`,
    /// though it took the request: every request of the account waits `until` then, where it said
    /// when, or a while.
    pub fn throttled(&self, sent: Sent, until: Option<Timestamp>) {
        self.hold(sent, until.and_then(|until| self.left(until)));
    }

    /// Holds every request of the account back for as long as the API `asked`, where it did, having
    /// turned down for asking too much one that went at `sent`.
    fn hold(&self, sent: Sent, asked: Option<Duration>) {
        self.quota.throttled(sent, asked.map(|asked| asked.min(LONGEST_ASKED)));
    }

    /// How long there is `until` then; none when it has gone by.
    fn left(&self, until: Timestamp) -> Option<Duration> {
        Duration::try_from(until.duration_since(self.now())).ok()
    }

    /// As [`Self::answer`], with when the request went, the quota told of the API turning it down for
    /// asking too much, and of nothing else.
    fn ask_when(&self, mut request: Request, units: Units, way: Way) -> Result<(Progress, Sent), SendError> {
        let authorization = request.headers.len();
        request.headers.push(("Authorization", String::new()));
        for _ in 1..TRIES {
            let (answer, sent) = self.exchange(&mut request, authorization, units, way)?;
            if !matches!(limit(answer.response.status, &answer.response.body), Some(Limit::Requests { .. })) {
                return Ok((answer, sent));
            }
        }
        self.exchange(&mut request, authorization, units, way)
    }

    /// `request` sent once with the account's access token in its header at `authorization`; once
    /// more with a new one when the API turned the token down in a way a new one may not be.
    fn exchange(
        &self,
        request: &mut Request,
        authorization: usize,
        units: Units,
        way: Way,
    ) -> Result<(Progress, Sent), SendError> {
        let token = self.tokens.token().map_err(SendError::TurnedBack)?;
        request.headers[authorization].1 = bearer(&token);
        let (answer, sent) = self.spend(request, units, way)?;
        if !self.outgrown(&token, &answer.response) {
            return Ok((answer, sent));
        }
        request.headers[authorization].1 = bearer(&self.tokens.token().map_err(SendError::TurnedBack)?);
        self.spend(request, units, way)
    }

    /// `request` sent once the quota has room for `units`, the quota told if the API turned it
    /// down for asking too much. A page in the API's place is no answer: it wasn't asked.
    fn spend(&self, request: &Request, units: Units, way: Way) -> Result<(Progress, Sent), SendError> {
        let name = self.service.name;
        let sent = self.quota.spend(units, self.priority).ok_or_else(|| SendError::TurnedBack(self.slow_down()))?;
        let answer = match way {
            Way::Alone => self.http.send(request).map(Progress::from),
            Way::InParts => self.http.upload(request),
        };
        let mut answer = answer.map_err(|error| web::unanswered(name, request, error))?;
        if way == Way::Alone || !is_of_an_upload(&answer) {
            answer.response = web::answered(name, answer.response)?;
        }
        let Response { status, retry_after, body, .. } = &answer.response;
        if let Some(Limit::Requests { until }) = limit(*status, body) {
            self.hold(sent, retry_after.or_else(|| self.left(until?)));
        }
        Ok((answer, sent))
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
        match limit(status, body) {
            Some(Limit::Requests { .. }) => return self.slow_down(),
            Some(Limit::Sending) => {
                return ServerError::RateLimited(format!("{name} lets this account send no more mail for now."));
            }
            None => {}
        }
        let said = reasons(body);
        let message = said.as_ref().map(|said| said.message.trim()).filter(|message| !message.is_empty());
        let why = |otherwise: String| message.map_or(otherwise, str::to_owned);
        match status {
            401 => ServerError::SignInRefused(format!(
                "Google no longer lets Ore reach this account’s {}.",
                self.service.reaches
            )),
            // The person didn't allow Ore all it asked for when they signed in.
            403 if is_not_allowed(body) => ServerError::SignInRefused(format!(
                "Google didn’t let Ore {}: sign in again, and allow it.",
                self.service.allows
            )),
            403 if said.as_ref().is_some_and(Said::shuts_out) => {
                ServerError::Unavailable(why(format!("{name} doesn’t let Ore in to this account.")))
            }
            413 => ServerError::Refused(why(format!("{name} takes nothing so large."))),
            408 | 500.. => ServerError::Unavailable(why(format!("{name} isn’t answering right now ({status})."))),
            // It met another at the same thing, and says nothing of what was asked.
            _ if said.as_ref().is_some_and(Said::is_aborted) => {
                ServerError::Unavailable(why(format!("{name} was busy with something else ({status}).")))
            }
            _ if said.is_some() => ServerError::Refused(why(format!("{name} answered {status}."))),
            _ => ServerError::Unavailable(format!("{name} answered {status}, and didn’t say why.")),
        }
    }

    /// What the account is told while the API holds it back for asking too much.
    fn slow_down(&self) -> ServerError {
        ServerError::RateLimited(format!("{} asked Ore to slow down for a while.", self.service.name))
    }
}

/// Whether `answer` says where an upload is taken, how much of it the API has, or that it is taken there no
/// more: by its status and header, with nothing after them that Google's servers may all the same call a page.
fn is_of_an_upload(answer: &Progress) -> bool {
    let is_told = match answer.response.status {
        308 | 404 | 410 => true,
        200..=299 => answer.place.is_some(),
        _ => false,
    };
    is_told && answer.response.body.is_empty()
}

/// `body`, JSON `service` answered, read as `T`.
pub(crate) fn read<'a, T: Deserialize<'a>>(service: &Service, body: &'a [u8]) -> Result<T, ServerError> {
    web::read(service.name, body)
}

#[cfg(test)]
pub(crate) mod testing;
#[cfg(test)]
mod tests;
