//! (Tests only.) Google Calendar in memory, behind [`Http`]: what Google Calendar sessions are tried
//! against, with Google's token server beside it. It keeps the account's calendar list and each
//! calendar's events ([`events`]) as Google Calendar writes them, numbers every change, and answers
//! the API's requests as Google Calendar does, as far as Ore asks:
//!
//! - It is asked only what the real one's discovery document says it can be ([`discovery`]).
//! - It says why it turns a request down in Google's words ([`refusing`]), and takes no event the
//!   real one wouldn't ([`checks`]).
//! - A list's pages show what there is as each is asked for, and end with a sync token that says
//!   how much had changed when the first was: what changes between the pages comes again by it. What
//!   others change of a calendar's own (its name, what it lets the account do) doesn't come by the
//!   calendar list's token, as Google's reference for it says.
//! - A calendar shared with the account may be put on its list by its id; one on the list already is
//!   a conflict (409).
//! - A calendar shared for its free and busy times alone lists no more than when its events are, each time a
//!   series takes as an event of its own.
//! - When a calendar on the list or shared with the account is busy comes from its events that take
//!   time, a series by its first time only; any other calendar asked about is `notFound`.
//!
//! - A batch of requests is answered by what each is on its own.
//!
//! What tests do to it stands for other devices and other people.

mod checks;
mod discovery;
mod events;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};

use jiff::Timestamp;
use ore_net::{FetchError, Http, Method, Request, Response};
use serde_json::{Map, Value, json};

use super::{GoogleCalendarAccount, GoogleCalendarSession};
use crate::google::testing::{answer, batched, nothing, refusing, token_server, tokens};
use crate::quota::testing::Stopwatch;
use crate::web::testing::{Query, decode};
use events::{bounds, merge};

const HOST: &str = "https://www.googleapis.com/calendar/v3";
const BATCH: &str = "https://www.googleapis.com/batch/calendar/v3";

/// Google Calendar in memory. Clones of the handle are the same Google Calendar.
pub(crate) struct GoogleCalendar {
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    trades: u32,
    /// Every request, each of a batch's as one of its own.
    asked: Vec<Request>,
    /// How many batches they came in, those on their own not counted.
    batches: usize,
    /// The account's calendar list, as Google Calendar writes each entry.
    calendars: Vec<Kept>,
    /// The calendars shared with the account that aren't on its list, as entries of it.
    shared: Vec<Value>,
    /// Each calendar's events, by its id.
    events: BTreeMap<String, Vec<Kept>>,
    colors: Value,
    settings: Vec<(String, String)>,
    /// The number of the last change.
    change: u64,
    /// Sync tokens from before this change have run out.
    forgotten: u64,
    /// The most items a page holds.
    per_page: usize,
    /// Answers the next requests of each method get in place of theirs, in order.
    failures: Vec<(Method, Response)>,
    /// The next batch is turned down whole with this.
    fails_batch: Option<Response>,
    /// The next request by this method is done, and its answer lost on the way.
    loses: Option<Method>,
}

/// A calendar or an event, and the change it last changed in. None is ever taken out, so its place
/// among the others names it.
struct Kept {
    resource: Value,
    changed: u64,
}

impl GoogleCalendar {
    /// Google Calendar with the account's own calendar, `me@gmail.com`, and nothing on it.
    pub fn new() -> Arc<Self> {
        let state = State {
            colors: json!({
                "calendar": { "1": { "background": "#ac725e", "foreground": "#1d1d1d" } },
                "event": { "1": { "background": "#a4bdfc", "foreground": "#1d1d1d" },
                           "11": { "background": "#dc2127", "foreground": "#1d1d1d" } },
            }),
            settings: vec![("defaultEventLength".to_owned(), "60".to_owned())],
            per_page: 1000,
            ..State::default()
        };
        let calendar = Arc::new(Self { state: Mutex::new(state) });
        calendar.add_calendar(json!({
            "id": "me@gmail.com", "summary": "me@gmail.com", "timeZone": "Asia/Bangkok", "accessRole": "owner",
            "primary": true, "selected": true, "backgroundColor": "#9fe1e7", "foregroundColor": "#000000",
            "defaultReminders": [{ "method": "popup", "minutes": 10 }],
            "conferenceProperties": { "allowedConferenceSolutionTypes": ["hangoutsMeet"] },
        }));
        calendar
    }

    /// Adds `entry` to the account's calendar list, with no events.
    pub fn add_calendar(&self, entry: Value) {
        let mut state = self.lock();
        let changed = state.next_change();
        let id = entry["id"].as_str().unwrap_or_default().to_owned();
        state.events.entry(id).or_default();
        state.calendars.push(Kept { resource: entry, changed });
    }

    /// Shares `entry`'s calendar with the account, for it to put on its list by its id.
    pub fn share(&self, entry: Value) {
        self.lock().shared.push(entry);
    }

    /// Changes the calendar `id` itself by `change`, as whoever owns it would: its name, or what it
    /// lets the account do.
    pub fn change_calendar(&self, id: &str, change: Value) {
        let mut state = self.lock();
        if let Some(kept) = state.calendars.iter_mut().find(|kept| kept.resource["id"] == id) {
            merge(&mut kept.resource, change);
        }
    }

    /// Takes the calendar `id` out of the account's list.
    pub fn remove_calendar(&self, id: &str) {
        self.lock().unsubscribe(id);
    }

    /// The calendar `id` in the account's list.
    pub fn calendar(&self, id: &str) -> Option<Value> {
        self.lock().calendars.iter().find(|kept| kept.resource["id"] == id).map(|kept| kept.resource.clone())
    }

    pub fn set_settings(&self, settings: &[(&str, &str)]) {
        self.lock().settings = settings.iter().map(|(id, value)| ((*id).to_owned(), (*value).to_owned())).collect();
    }

    /// Lets pages hold no more than `most` items.
    pub fn page_by(&self, most: usize) {
        self.lock().per_page = most;
    }

    /// Lets every sync token given so far run out.
    pub fn forget_tokens(&self) {
        let mut state = self.lock();
        state.forgotten = state.next_change();
    }

    /// The next request by `method` is answered with `response`, whatever it asks.
    pub fn answer_next(&self, method: Method, response: Response) {
        self.lock().failures.push((method, response));
    }

    /// The next request by `method` is done, and its answer lost on the way.
    pub fn lose_answer_to(&self, method: Method) {
        self.lock().loses = Some(method);
    }

    /// The next batch is answered with `response`, none of its requests being asked.
    pub fn answer_next_batch(&self, response: Response) {
        self.lock().fails_batch = Some(response);
    }

    /// How many batches it was asked.
    pub fn batches(&self) -> usize {
        self.lock().batches
    }

    /// The requests asked of Google Calendar, in order, each of a batch's as one of its own.
    pub fn asked(&self) -> Vec<Request> {
        self.lock().asked.clone()
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }
}

/// A session with the account on `calendar`.
pub(crate) fn session(calendar: &Arc<GoogleCalendar>) -> GoogleCalendarSession {
    session_through(calendar.clone())
}

/// A session with the account, reached through `http`.
pub(crate) fn session_through(http: Arc<dyn Http>) -> GoogleCalendarSession {
    GoogleCalendarAccount::new(http.clone(), tokens(http), Stopwatch::new()).session()
}

impl Http for GoogleCalendar {
    fn send(&self, request: &Request) -> Result<Response, FetchError> {
        if let Some(traded) = token_server(request, &mut self.lock().trades) {
            return Ok(traded);
        }
        if request.url == BATCH {
            return self.batch(request);
        }
        discovery::holds(request);
        let mut state = self.lock();
        state.asked.push(request.clone());
        if let Some(failure) = state.failures.iter().position(|(method, _)| *method == request.method) {
            return Ok(state.failures.remove(failure).1);
        }
        let signed_in =
            request.headers.iter().any(|(name, value)| *name == "Authorization" && value.starts_with("Bearer token-"));
        if !signed_in {
            return Ok(refusing(401, "authError", "Invalid Credentials"));
        }
        let answered = state.answer(request);
        if state.loses.take_if(|method| *method == request.method).is_some() {
            return Err(FetchError::Unanswered("connection reset".to_owned()));
        }
        Ok(answered)
    }
}

impl GoogleCalendar {
    /// Each of the requests in `batch`, answered as if it came alone.
    fn batch(&self, batch: &Request) -> Result<Response, FetchError> {
        let mut state = self.lock();
        state.batches += 1;
        if let Some(failure) = state.fails_batch.take() {
            return Ok(failure);
        }
        drop(state);
        let header = |wanted| batch.headers.iter().find(|(name, _)| *name == wanted).map(|(_, value)| value.clone());
        let authorization = header("Authorization").unwrap_or_default();
        let mut lost = None;
        let answered = batched(&header("Content-Type").unwrap_or_default(), &batch.body, |method, path, _, _| {
            assert_eq!(method, Method::Get, "a batch only reads");
            let request = Request::new(method, format!("https://www.googleapis.com{path}"));
            self.send(&request.header("Authorization", authorization.clone())).unwrap_or_else(|error| {
                lost = Some(error);
                nothing(500)
            })
        });
        lost.map_or(Ok(answered), Err)
    }
}

impl State {
    fn next_change(&mut self) -> u64 {
        self.change += 1;
        self.change
    }

    fn answer(&mut self, request: &Request) -> Response {
        let Some(rest) = request.url.strip_prefix(HOST) else { return not_found() };
        let (path, query) = Query::split(rest);
        let segments: Vec<String> = path.trim_start_matches('/').split('/').map(decode).collect();
        let segments: Vec<&str> = segments.iter().map(String::as_str).collect();
        let body: Value = serde_json::from_slice(&request.body).unwrap_or(Value::Null);
        let version = request.headers.iter().find(|(name, _)| *name == "If-Match").map(|(_, value)| value.as_str());
        match (request.method, segments.as_slice()) {
            (Method::Get, ["users", "me", "calendarList"]) => self.calendar_list(&query),
            (Method::Post, ["users", "me", "calendarList"]) => self.subscribe(body),
            (Method::Patch, ["users", "me", "calendarList", id]) => self.patch_calendar(id, body),
            (Method::Delete, ["users", "me", "calendarList", id]) => self.unsubscribe(id),
            (Method::Post, ["freeBusy"]) => self.free_busy(&body),
            (Method::Get, ["colors"]) => answer(200, &self.colors.to_string()),
            (Method::Get, ["users", "me", "settings"]) => {
                let items: Vec<Value> =
                    self.settings.iter().map(|(id, value)| json!({ "id": id, "value": value })).collect();
                answer(200, &json!({ "items": items }).to_string())
            }
            (Method::Get, ["calendars", calendar, "events"]) => self.list_events(calendar, &query),
            (Method::Post, ["calendars", calendar, "events"]) => self.insert(calendar, body),
            (Method::Get, ["calendars", calendar, "events", id]) => self.get_event(calendar, id),
            (Method::Get, ["calendars", calendar, "events", series, "instances"]) => {
                self.instances(calendar, series, &query)
            }
            (Method::Patch, ["calendars", calendar, "events", id]) => self.patch(calendar, id, body, version),
            (Method::Delete, ["calendars", calendar, "events", id]) => self.delete(calendar, id),
            (Method::Post, ["calendars", calendar, "events", id, "move"]) => {
                self.move_event(calendar, id, query.get("destination").unwrap_or_default())
            }
            _ => not_found(),
        }
    }

    /// When each calendar `body` asks about is busy over its times.
    fn free_busy(&self, body: &Value) -> Response {
        let moment = |name: &str| body[name].as_str().and_then(|at| at.parse::<Timestamp>().ok());
        let (Some(from), Some(until)) = (moment("timeMin"), moment("timeMax")) else {
            return refusing(400, "required", "Missing timeMin parameter.");
        };
        let known = |id: &str| {
            self.calendars.iter().any(|kept| kept.resource["id"] == id && kept.resource["deleted"] != true)
                || self.shared.iter().any(|entry| entry["id"] == id)
        };
        let busy = |id: &str| -> Vec<Value> {
            let events = self.events.get(id).map(Vec::as_slice).unwrap_or_default();
            events
                .iter()
                .map(|kept| &kept.resource)
                .filter(|event| event["status"] != "cancelled" && event["transparency"] != "transparent")
                .filter_map(|event| match bounds(event) {
                    (Some(start), Some(end)) if start < until && end > from => {
                        Some(json!({ "start": start.max(from).to_string(), "end": end.min(until).to_string() }))
                    }
                    _ => None,
                })
                .collect()
        };
        let mut calendars = Map::new();
        for id in body["items"].as_array().into_iter().flatten().filter_map(|item| item["id"].as_str()) {
            let said = if known(id) {
                json!({ "busy": busy(id) })
            } else {
                json!({ "errors": [{ "domain": "global", "reason": "notFound" }], "busy": [] })
            };
            calendars.insert(id.to_owned(), said);
        }
        answer(200, &json!({ "kind": "calendar#freeBusy", "calendars": calendars }).to_string())
    }

    fn calendar_list(&self, query: &Query) -> Response {
        let since = match self.since(query, &["minAccessRole"]) {
            Ok(since) => since,
            Err(refused) => return refused,
        };
        self.page(query, &self.calendars, |kept| match since {
            Some(since) => kept.changed > since,
            None => kept.resource["deleted"] != true,
        })
    }

    /// The change the sync token `query` names saw up to, none when it names none. Refused when it
    /// has run out, or comes with one of `others`, which no read of what changed may name.
    fn since(&self, query: &Query, others: &[&str]) -> Result<Option<u64>, Response> {
        let Some(token) = query.get("syncToken") else { return Ok(None) };
        if others.iter().any(|name| query.get(name).is_some()) {
            let message = "Sync token cannot be used with other query restrictions.";
            return Err(refusing(400, "syncTokenWithRequestedOrdering", message));
        }
        let Some(change) = token.strip_prefix("sync-").and_then(|change| change.parse().ok()) else {
            return Err(refusing(400, "invalid", "Invalid sync token value."));
        };
        if change < self.forgotten {
            let message = "Sync token is no longer valid, a full sync is required.";
            return Err(refusing(410, "fullSyncRequired", message));
        }
        Ok(Some(change))
    }

    /// The page `query` names of the entries of `kept` that `lists` takes: as many as a page holds
    /// from the place its token names on, or from the first. A page's token says that place, and how
    /// much had changed when the first page was read, which the last page's sync token says.
    fn page(&self, query: &Query, kept: &[Kept], lists: impl Fn(&Kept) -> bool) -> Response {
        let (seen, first) = match query.get("pageToken") {
            None => (self.change, 0),
            Some(token) => {
                let place = token.strip_prefix("page-").and_then(|place| place.split_once('-'));
                match place.and_then(|(seen, first)| Some((seen.parse().ok()?, first.parse().ok()?))) {
                    Some(place) => place,
                    None => return refusing(400, "invalid", "Invalid page token value."),
                }
            }
        };
        let mut rest = kept.iter().enumerate().skip(first).filter(|(_, kept)| lists(kept));
        let items: Vec<Value> = rest.by_ref().take(self.per_page).map(|(_, kept)| listed(&kept.resource)).collect();
        let mut page = json!({ "items": items });
        match rest.next() {
            Some((place, _)) => page["nextPageToken"] = format!("page-{seen}-{place}").into(),
            None => page["nextSyncToken"] = format!("sync-{seen}").into(),
        }
        answer(200, &page.to_string())
    }

    /// Puts the calendar `body` names on the list, as `body` says: one shared with the account, or
    /// one it took off. One on it already is a conflict.
    fn subscribe(&mut self, body: Value) -> Response {
        let id = body["id"].as_str().unwrap_or_default().to_owned();
        let changed = self.next_change();
        if let Some(kept) = self.calendars.iter_mut().find(|kept| kept.resource["id"] == id.as_str()) {
            if kept.resource["deleted"] != true {
                return refusing(409, "duplicate", "The requested identifier already exists.");
            }
            merge(&mut kept.resource, json!({ "deleted": null }));
            merge(&mut kept.resource, body);
            kept.changed = changed;
            return answer(200, &kept.resource.to_string());
        }
        let Some(at) = self.shared.iter().position(|entry| entry["id"] == id.as_str()) else { return not_found() };
        let mut entry = self.shared.remove(at);
        merge(&mut entry, body);
        self.events.entry(id).or_default();
        self.calendars.push(Kept { resource: entry.clone(), changed });
        answer(200, &entry.to_string())
    }

    /// Takes calendar `id` off the list, as a later read of what changed in it says.
    fn unsubscribe(&mut self, id: &str) -> Response {
        let changed = self.next_change();
        let Some(kept) =
            self.calendars.iter_mut().find(|kept| kept.resource["id"] == id && kept.resource["deleted"] != true)
        else {
            return not_found();
        };
        kept.resource["deleted"] = true.into();
        kept.changed = changed;
        nothing(204)
    }

    fn patch_calendar(&mut self, id: &str, body: Value) -> Response {
        let changed = self.next_change();
        let Some(kept) =
            self.calendars.iter_mut().find(|kept| kept.resource["id"] == id && kept.resource["deleted"] != true)
        else {
            return not_found();
        };
        merge(&mut kept.resource, body);
        kept.changed = changed;
        answer(200, &kept.resource.to_string())
    }
}

/// `resource` as a list gives it: of one cancelled, all that Google promises of it.
fn listed(resource: &Value) -> Value {
    if resource["status"] != "cancelled" {
        return resource.clone();
    }
    let kept = ["id", "status", "recurringEventId", "originalStartTime"];
    let kept = kept.into_iter().filter_map(|name| Some((name.to_owned(), resource.get(name)?.clone())));
    Value::Object(kept.collect())
}

fn not_found() -> Response {
    refusing(404, "notFound", "Not Found")
}
