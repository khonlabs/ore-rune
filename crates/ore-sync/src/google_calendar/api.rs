//! Asking Google Calendar's API (`calendar/v3`) on an account's behalf, through what every Google
//! API shares ([`Google`]). Calendars' ids hold `@` and `#`, and events' ids may, so every id goes
//! into a path escaped.
//!
//! Besides the refusals every Google API gives, three answers say something of what was asked:
//! nothing there (404, or 410 for an event deleted or a sync token run out), an id already taken
//! by an event made or a calendar already on the list (409), and an event changed since the
//! version a change was made on (412). They count only in Google Calendar's own words: an event it is
//! said to have nothing of goes from here too, so anything else on the way saying so isn't taken for
//! it. A read of a calendar's events tells the two kinds of nothing apart: a calendar gone (404) is
//! not a sync token Google Calendar no longer takes (410, or 400 for one it can't read). Asking when
//! people are busy, a refusal for what the person didn't allow Ore when they signed in stops only
//! that question.

use std::sync::Arc;

use jiff::Timestamp;
use ore_calendar::InstanceStart;
use ore_calendar::sync::EventRead;
use ore_core::ServerError;
use ore_net::{Http, Method, Request, Response};
use ore_oauth::AccessTokens;
use serde::de::DeserializeOwned;
use serde_json::Value;

use super::resources::{CalendarListEntry, CalendarListPage, Colors, Event, EventsPage, FreeBusy, SettingsPage};
use crate::Timer;
use crate::google::batch::Item;
use crate::google::{self, Google, Service, query, segment};
use crate::quota::{Budget, Units};

/// Google Calendar, as what goes wrong asking it is told, and what Ore spends of the quota it gives
/// each account: 600 units a minute (developers.google.com/workspace/calendar/api/guides/quotas).
static CALENDAR: Service = Service {
    name: "Google Calendar",
    reaches: "calendars",
    allows: "see and change this account’s calendars",
    budget: Budget::under(600),
    host: HOST,
    batch: "/batch/calendar/v3",
};

/// What a request costs of the quota.
const REQUEST: Units = 1;

/// What a patch does, of an event or of a calendar in the list
/// (developers.google.com/workspace/calendar/api/v3/reference/events/patch).
const PATCH: Units = 3;

/// Where Google Calendar's API answers.
const HOST: &str = "https://www.googleapis.com";

/// The API on its host, which every request names what it asks under.
const API: &str = "/calendar/v3";

/// The most events a page of a calendar's holds: enough that a year of a busy calendar takes a
/// few pages, little enough that a page comes quickly.
const EVENTS_PER_PAGE: &str = "500";

/// The most calendars a page of the account's list holds: as many as Google Calendar gives.
const CALENDARS_PER_PAGE: &str = "250";

/// The most calendars one question of when people are busy asks about: as many as Google Calendar
/// answers for.
pub(super) const BUSY_PER_QUERY: usize = 50;

/// Why Google Calendar turns down a change for all the account made on it lately, beyond what it lets
/// anyone make or invite (developers.google.com/workspace/calendar/api/guides/errors).
const USED_UP: &str = "quotaExceeded";

/// Why such a change waits: others, and what is read, may still go through.
const TOO_MANY_CHANGES: &str = "Google Calendar takes no more changes like this from this account for a while.";

/// Why nobody's busy time shows when the person didn't let Ore see it as they signed in: the
/// calendars go on, only this waits for them to sign in again.
const BUSY_NOT_ALLOWED: &str = "Google didn’t let Ore see when people are busy: sign in again, and allow it.";

/// How Google Calendar answered a request about something it may not have.
#[derive(Debug)]
pub(super) enum Reply<T> {
    Done(T),
    /// It has nothing there: never had, deleted it, or the sync token named has run out.
    Gone,
    /// An event made under an id already taken, or changed on a version since replaced.
    Conflict,
}

/// What a read of a calendar's events found.
#[derive(Debug)]
pub(super) enum Events {
    Page(EventsPage),
    /// Google Calendar doesn't take the sync token read by: it ran out (410), or isn't one it can
    /// read (400). The calendar is to be read whole again.
    Expired,
    /// Google Calendar has no such calendar, or no longer lets the account read it.
    Missing,
}

/// Whom Google Calendar tells of a change to an event, by email.
#[derive(Clone, Copy, Debug)]
pub(super) enum Telling {
    /// Every guest.
    Everyone,
    /// Only those whose calendar isn't Google's: the email is all that tells it of the change.
    Outsiders,
    Nobody,
}

impl Telling {
    /// The guests are told, when the person wants them to be.
    pub fn guests(notify: bool) -> Self {
        if notify { Self::Everyone } else { Self::Nobody }
    }

    /// The word for it in a query (`sendUpdates`).
    fn name(self) -> &'static str {
        match self {
            Self::Everyone => "all",
            Self::Outsiders => "externalOnly",
            Self::Nobody => "none",
        }
    }
}

/// The way to an account's calendars on Google Calendar. Each clone asks with the same access
/// token, and spends from the same allowance of the account's quota.
#[derive(Clone)]
pub(crate) struct Api {
    google: Google,
}

impl Api {
    pub fn new(http: Arc<dyn Http>, tokens: Arc<AccessTokens>, timer: Arc<dyn Timer>) -> Self {
        Self { google: Google::new(http, tokens, &CALENDAR, timer) }
    }

    /// What time it is.
    pub fn now(&self) -> Timestamp {
        self.google.now()
    }

    /// `request` sent, once the account's quota has room for it.
    fn send(&self, request: Request) -> Result<Response, ServerError> {
        let units = if request.method == Method::Patch { PATCH } else { REQUEST };
        self.google.send(request, units)
    }

    /// A page of the account's calendar list: what changed since `token`, or all of it for none.
    /// Calendars taken out of the list and hidden ones are listed too, saying so.
    pub fn calendar_list(
        &self,
        token: Option<&str>,
        page: Option<&str>,
    ) -> Result<Reply<CalendarListPage>, ServerError> {
        let mut pairs = vec![("maxResults", CALENDARS_PER_PAGE), ("showDeleted", "true"), ("showHidden", "true")];
        pairs.extend(token.map(|token| ("syncToken", token)));
        pairs.extend(page.map(|page| ("pageToken", page)));
        self.reply(Request::get(format!("{HOST}{API}/users/me/calendarList{}", query(&pairs))))
    }

    pub fn colors(&self) -> Result<Colors, ServerError> {
        match self.reply(Request::get(format!("{HOST}{API}/colors")))? {
            Reply::Done(colors) => Ok(colors),
            Reply::Gone | Reply::Conflict => Err(ServerError::Garbled("Google Calendar has no colours.".to_owned())),
        }
    }

    /// A page of the account's calendar settings. They only add to the calendar, so one the person
    /// didn't allow Ore to see is refused as no more than that, the calendar going on without.
    pub fn settings(&self, page: Option<&str>) -> Result<SettingsPage, ServerError> {
        let mut pairs = vec![("maxResults", CALENDARS_PER_PAGE)];
        pairs.extend(page.map(|page| ("pageToken", page)));
        let response = self.send(Request::get(format!("{HOST}{API}/users/me/settings{}", query(&pairs))))?;
        if response.status == 403 && google::is_not_allowed(&response.body) {
            return Err(ServerError::Refused("Google didn’t let Ore see this account’s calendar settings.".to_owned()));
        }
        match self.status(&response)? {
            Reply::Done(()) => google::read(&CALENDAR, &response.body),
            Reply::Gone | Reply::Conflict => Err(ServerError::Garbled("Google Calendar has no settings.".to_owned())),
        }
    }

    /// A page of `calendar`'s events by `read`. Series come whole, with the instances changed or
    /// cancelled on their own beside them; a read of what changed lists what was deleted too. A
    /// search is Google Calendar's own: the words in the title, place, details or people.
    pub fn events(&self, calendar: &str, read: &EventRead, page: Option<&str>) -> Result<Events, ServerError> {
        let response = self.send(Request::get(format!("{HOST}{}", events_page(calendar, read, page))))?;
        self.listed(read, &response)
    }

    /// The first page of each calendar's events by the read beside it, as [`Self::events`] gives it,
    /// all asked at once.
    pub fn events_of(&self, reads: &[(&str, &EventRead)]) -> Result<Vec<Result<Events, ServerError>>, ServerError> {
        let items: Vec<Item> =
            reads.iter().map(|(calendar, read)| Item::get(events_page(calendar, read, None), REQUEST)).collect();
        let answers = self.google.batch(&items)?;
        Ok(reads.iter().zip(answers).map(|((_, read), answer)| self.listed(read, &answer)).collect())
    }

    /// What Google Calendar answered in `response` to being asked for a page of `read`.
    fn listed(&self, read: &EventRead, response: &Response) -> Result<Events, ServerError> {
        match response.status {
            200..=299 => Ok(Events::Page(google::read(&CALENDAR, &response.body)?)),
            400 | 410 if is_said(response) && matches!(read, EventRead::Changes(_)) => Ok(Events::Expired),
            404 if is_said(response) => Ok(Events::Missing),
            status => Err(self.google.refusal(status, &response.body)),
        }
    }

    /// The event `id` on `calendar`, cancelled when it was deleted not long ago.
    pub fn event(&self, calendar: &str, id: &str) -> Result<Reply<Event>, ServerError> {
        self.reply(Request::get(format!("{}/{}", events(calendar), segment(id))))
    }

    /// The instance of the series `series` on `calendar` that the series puts at `start`, whether
    /// it changed on its own or not, cancelled or not; none when the series puts none there.
    pub fn instance(&self, calendar: &str, series: &str, start: InstanceStart) -> Result<Option<Event>, ServerError> {
        let original = match start {
            InstanceStart::Day(day) => day.to_string(),
            InstanceStart::At(at) => at.to_string(),
        };
        let pairs = [("originalStart", original.as_str()), ("showDeleted", "true")];
        let url = format!("{}/{}/instances{}", events(calendar), segment(series), query(&pairs));
        match self.reply::<EventsPage>(Request::get(url))? {
            Reply::Done(page) => Ok(page.items.into_iter().next()),
            Reply::Gone | Reply::Conflict => Ok(None),
        }
    }

    /// Makes the event `body` on `calendar`, telling those `telling` says.
    pub fn insert(&self, calendar: &str, body: &Value, telling: Telling) -> Result<Reply<Event>, ServerError> {
        let url = format!("{}{}", events(calendar), query(&changing(telling)));
        self.reply(json(Request::post(url), body))
    }

    /// Changes the event `id` on `calendar` by `body`, telling those `telling` says; with `version`,
    /// only if nobody changed it since.
    pub fn patch(
        &self,
        calendar: &str,
        id: &str,
        body: &Value,
        telling: Telling,
        version: Option<&str>,
    ) -> Result<Reply<Event>, ServerError> {
        let url = format!("{}/{}{}", events(calendar), segment(id), query(&changing(telling)));
        let mut request = json(Request::new(Method::Patch, url), body);
        if let Some(version) = version {
            request = request.header("If-Match", version);
        }
        self.reply(request)
    }

    /// Deletes the event `id` on `calendar`, telling those `telling` says.
    pub fn delete(&self, calendar: &str, id: &str, telling: Telling) -> Result<Reply<()>, ServerError> {
        let url = format!("{}/{}{}", events(calendar), segment(id), query(&[("sendUpdates", telling.name())]));
        self.status(&self.send(Request::new(Method::Delete, url))?)
    }

    /// Moves the event `id` from `calendar` to `destination`, which then organizes it.
    pub fn move_to(
        &self,
        calendar: &str,
        id: &str,
        destination: &str,
        telling: Telling,
    ) -> Result<Reply<Event>, ServerError> {
        let pairs = [("destination", destination), ("sendUpdates", telling.name())];
        let url = format!("{}/{}/move{}", events(calendar), segment(id), query(&pairs));
        self.reply(Request::post(url))
    }

    /// Changes how `calendar` shows in the account's list by `body`.
    pub fn patch_calendar(&self, calendar: &str, body: &Value) -> Result<Reply<CalendarListEntry>, ServerError> {
        let url =
            format!("{HOST}{API}/users/me/calendarList/{}{}", segment(calendar), query(&[("colorRgbFormat", "true")]));
        self.reply(json(Request::new(Method::Patch, url), body))
    }

    /// Puts a calendar on the account's list by `body`, which names it.
    pub fn subscribe(&self, body: &Value) -> Result<Reply<CalendarListEntry>, ServerError> {
        let url = format!("{HOST}{API}/users/me/calendarList{}", query(&[("colorRgbFormat", "true")]));
        self.reply(json(Request::post(url), body))
    }

    /// Takes `calendar` off the account's list.
    pub fn unsubscribe(&self, calendar: &str) -> Result<Reply<()>, ServerError> {
        let url = format!("{HOST}{API}/users/me/calendarList/{}", segment(calendar));
        self.status(&self.send(Request::new(Method::Delete, url))?)
    }

    /// When the calendars `body` names are busy.
    pub fn free_busy(&self, body: &Value) -> Result<FreeBusy, ServerError> {
        let response = self.send(json(Request::post(format!("{HOST}{API}/freeBusy")), body))?;
        match response.status {
            200..=299 => google::read(&CALENDAR, &response.body),
            403 if google::is_not_allowed(&response.body) => Err(ServerError::Refused(BUSY_NOT_ALLOWED.to_owned())),
            status => Err(self.google.refusal(status, &response.body)),
        }
    }

    /// What Google Calendar answered `request`, read as `T`.
    fn reply<T: DeserializeOwned>(&self, request: Request) -> Result<Reply<T>, ServerError> {
        let response = self.send(request)?;
        Ok(match self.status(&response)? {
            Reply::Done(()) => Reply::Done(google::read(&CALENDAR, &response.body)?),
            Reply::Gone => Reply::Gone,
            Reply::Conflict => Reply::Conflict,
        })
    }

    /// What `response` says of what was asked; any other refusal, its error.
    fn status(&self, response: &Response) -> Result<Reply<()>, ServerError> {
        match response.status {
            200..=299 => Ok(Reply::Done(())),
            404 | 410 if is_said(response) => Ok(Reply::Gone),
            409 | 412 if is_said(response) => Ok(Reply::Conflict),
            403 if google::reasons(&response.body).is_some_and(|said| said.has_any(&[USED_UP])) => {
                Err(ServerError::Unavailable(TOO_MANY_CHANGES.to_owned()))
            }
            status => Err(self.google.refusal(status, &response.body)),
        }
    }
}

/// Whether Google Calendar turned a request down itself, saying so in its own words.
fn is_said(response: &Response) -> bool {
    google::reasons(&response.body).is_some()
}

/// Where `calendar`'s events are.
fn events(calendar: &str) -> String {
    format!("{HOST}{}", events_path(calendar))
}

/// The same, on the API's host.
fn events_path(calendar: &str) -> String {
    format!("{API}/calendars/{}/events", segment(calendar))
}

/// The page of `calendar`'s events by `read` that `page` names, or the first, on the API's host.
fn events_page(calendar: &str, read: &EventRead, page: Option<&str>) -> String {
    let bounds: Vec<(&str, String)> = match read {
        EventRead::Between(window) | EventRead::Past(window) => {
            vec![("timeMin", window.start.to_string()), ("timeMax", window.end.to_string())]
        }
        EventRead::Since(since) => vec![("timeMin", since.to_string())],
        EventRead::Changes(token) => vec![("syncToken", token.clone())],
        EventRead::Matching(words) => vec![("q", words.clone())],
    };
    let mut pairs = vec![("maxResults", EVENTS_PER_PAGE)];
    pairs.extend(bounds.iter().map(|(name, value)| (*name, value.as_str())));
    pairs.extend(page.map(|page| ("pageToken", page)));
    format!("{}{}", events_path(calendar), query(&pairs))
}

/// What every request that makes or changes an event asks: who is told, that calls are asked for and
/// kept (`conferenceDataVersion`), and attached files kept.
fn changing(telling: Telling) -> [(&'static str, &'static str); 3] {
    [("sendUpdates", telling.name()), ("conferenceDataVersion", "1"), ("supportsAttachments", "true")]
}

fn json(request: Request, body: &Value) -> Request {
    request.body("application/json; charset=UTF-8", body.to_string().into_bytes())
}

#[cfg(test)]
mod tests;
