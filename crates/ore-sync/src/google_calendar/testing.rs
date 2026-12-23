//! (Tests only.) Google Calendar in memory, behind [`Http`]: what Google Calendar sessions are tried
//! against, with Google's token server beside it. It keeps the account's calendar list and each
//! calendar's events as Google Calendar writes them, numbers every change, and answers the API's
//! requests as Google Calendar does, as far as Ore asks: a sync token is the number of the last
//! change a read saw, an instance a series makes has the id `<series>_<start>`, a patch merges into
//! what is there, and a search (`q`) finds the events that hold each word, without regard to case,
//! in their title, place, details or people. A calendar shared with the account may be put on its
//! list by its id; one on the list already is a conflict (409). When a calendar on the list or
//! shared with the account is busy comes from its events that take time, a series by its first time
//! only; any other calendar asked about is `notFound`. What tests do to it stands for other devices
//! and other people.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};

use jiff::Timestamp;
use ore_calendar::InstanceStart;
use ore_net::{FetchError, Http, Method, Request, Response};
use percent_encoding::percent_decode_str;
use serde_json::{Map, Value, json};

use super::{GoogleCalendarAccount, GoogleCalendarSession};
use crate::google::testing::{answer, token_server, tokens};
use crate::quota::testing::Stopwatch;

const HOST: &str = "https://www.googleapis.com/calendar/v3";

/// Google Calendar in memory. Clones of the handle are the same Google Calendar.
pub(crate) struct GoogleCalendar {
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    trades: u32,
    asked: Vec<Request>,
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
    /// The next request is done, and its answer lost on the way.
    loses_next: bool,
}

/// A calendar or an event, and the change it last changed in.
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

    /// Takes the calendar `id` out of the account's list.
    pub fn remove_calendar(&self, id: &str) {
        let mut state = self.lock();
        let changed = state.next_change();
        if let Some(kept) = state.calendars.iter_mut().find(|kept| kept.resource["id"] == id) {
            kept.resource["deleted"] = true.into();
            kept.changed = changed;
        }
    }

    /// Puts `event` on `calendar` as it is, as someone else would, or changes it to it.
    pub fn put(&self, calendar: &str, mut event: Value) {
        let mut state = self.lock();
        let changed = state.next_change();
        event["etag"] = format!("\"{changed}\"").into();
        let events = state.events.entry(calendar.to_owned()).or_default();
        events.retain(|kept| kept.resource["id"] != event["id"]);
        events.push(Kept { resource: event, changed });
    }

    /// The event `id` on `calendar`, as Google Calendar has it.
    pub fn event(&self, calendar: &str, id: &str) -> Option<Value> {
        self.lock().find(calendar, id).map(|kept| kept.resource.clone())
    }

    /// The ids of `calendar`'s events, cancelled ones too.
    pub fn ids(&self, calendar: &str) -> Vec<String> {
        let state = self.lock();
        let events = state.events.get(calendar).map(Vec::as_slice).unwrap_or_default();
        events.iter().map(|kept| kept.resource["id"].as_str().unwrap_or_default().to_owned()).collect()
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
        state.forgotten = state.change + 1;
    }

    /// The next request by `method` is answered `status` with `json`, whatever it asks.
    pub fn fail_next(&self, method: Method, status: u16, json: &str) {
        self.lock().failures.push((method, answer(status, json)));
    }

    /// The next request is done, and its answer lost on the way.
    pub fn lose_next_answer(&self) {
        self.lock().loses_next = true;
    }

    /// The requests asked of Google Calendar, in order.
    pub fn asked(&self) -> Vec<Request> {
        self.lock().asked.clone()
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }
}

/// A session with the account on `calendar`.
pub(crate) fn session(calendar: &Arc<GoogleCalendar>) -> GoogleCalendarSession {
    GoogleCalendarAccount::new(calendar.clone(), tokens(calendar.clone()), Stopwatch::new()).session()
}

impl Http for GoogleCalendar {
    fn send(&self, request: &Request) -> Result<Response, FetchError> {
        let mut state = self.lock();
        if let Some(traded) = token_server(request, &mut state.trades) {
            return Ok(traded);
        }
        state.asked.push(request.clone());
        if let Some(failure) = state.failures.iter().position(|(method, _)| *method == request.method) {
            return Ok(state.failures.remove(failure).1);
        }
        let signed_in =
            request.headers.iter().any(|(name, value)| *name == "Authorization" && value.starts_with("Bearer token-"));
        if !signed_in {
            return Ok(answer(401, "{}"));
        }
        let answered = state.answer(request);
        if std::mem::take(&mut state.loses_next) {
            return Err(FetchError::Unanswered("connection reset".to_owned()));
        }
        Ok(answered)
    }
}

impl State {
    fn next_change(&mut self) -> u64 {
        self.change += 1;
        self.change
    }

    fn find(&self, calendar: &str, id: &str) -> Option<&Kept> {
        self.events.get(calendar)?.iter().find(|kept| kept.resource["id"] == id)
    }

    fn find_mut(&mut self, calendar: &str, id: &str) -> Option<&mut Kept> {
        self.events.get_mut(calendar)?.iter_mut().find(|kept| kept.resource["id"] == id)
    }

    fn answer(&mut self, request: &Request) -> Response {
        let Some(rest) = request.url.strip_prefix(HOST) else { return answer(404, "{}") };
        let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
        let query: BTreeMap<String, String> = query
            .split('&')
            .filter_map(|pair| pair.split_once('='))
            .map(|(name, value)| (name.to_owned(), decode(value)))
            .collect();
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
            (Method::Get, ["calendars", calendar, "events", id]) => match self.find(calendar, id) {
                Some(kept) => answer(200, &kept.resource.to_string()),
                None => answer(404, "{}"),
            },
            (Method::Get, ["calendars", calendar, "events", series, "instances"]) => {
                let original = query.get("originalStart").cloned().unwrap_or_default();
                let items: Vec<Value> = self.instance(calendar, series, &original).into_iter().collect();
                answer(200, &json!({ "items": items }).to_string())
            }
            (Method::Patch, ["calendars", calendar, "events", id]) => self.patch(calendar, id, body, version),
            (Method::Delete, ["calendars", calendar, "events", id]) => self.delete(calendar, id),
            (Method::Post, ["calendars", calendar, "events", id, "move"]) => {
                let destination = query.get("destination").cloned().unwrap_or_default();
                self.move_event(calendar, id, &destination)
            }
            _ => answer(404, "{}"),
        }
    }

    /// When each calendar `body` asks about is busy over its times.
    fn free_busy(&self, body: &Value) -> Response {
        let moment = |name: &str| body[name].as_str().and_then(|at| at.parse::<Timestamp>().ok());
        let (Some(from), Some(until)) = (moment("timeMin"), moment("timeMax")) else { return answer(400, "{}") };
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

    fn calendar_list(&self, query: &BTreeMap<String, String>) -> Response {
        let since = match query.get("syncToken").map(|token| self.token(token)) {
            Some(Some(since)) => Some(since),
            Some(None) => return answer(410, r#"{"error":{"code":410,"message":"Sync token is no longer valid."}}"#),
            None => None,
        };
        let entries = self.calendars.iter().filter(|kept| match since {
            Some(since) => kept.changed > since,
            None => kept.resource["deleted"] != true,
        });
        self.page(entries.map(|kept| kept.resource.clone()).collect(), query)
    }

    fn list_events(&self, calendar: &str, query: &BTreeMap<String, String>) -> Response {
        let Some(events) = self.events.get(calendar) else { return answer(404, "{}") };
        let since = match query.get("syncToken").map(|token| self.token(token)) {
            Some(Some(since)) => Some(since),
            Some(None) => return answer(410, r#"{"error":{"code":410,"message":"Sync token is no longer valid."}}"#),
            None => None,
        };
        let moment = |name: &str| query.get(name).and_then(|at| at.parse::<Timestamp>().ok());
        let (from, until) = (moment("timeMin"), moment("timeMax"));
        let words: Vec<String> =
            query.get("q").map_or_else(Vec::new, |q| q.split_whitespace().map(str::to_lowercase).collect());
        let items = events.iter().filter(|kept| {
            let event = &kept.resource;
            if let Some(since) = since {
                return kept.changed > since;
            }
            // Cancelled instances still list: they keep their series from making them.
            let cancelled = event["status"] == "cancelled";
            if cancelled && event.get("recurringEventId").is_none() {
                return false;
            }
            let (start, end) = bounds(event);
            let repeats = event.get("recurrence").is_some();
            from.is_none_or(|from| repeats || end.is_none_or(|end| end > from))
                && until.is_none_or(|until| start.is_none_or(|start| start < until))
                && holds(event, &words)
        });
        self.page(items.map(|kept| kept.resource.clone()).collect(), query)
    }

    /// `items` a page at a time, the last page with a token for what changes next.
    fn page(&self, items: Vec<Value>, query: &BTreeMap<String, String>) -> Response {
        let first: usize = query.get("pageToken").and_then(|page| page.parse().ok()).unwrap_or(0);
        let last = (first + self.per_page).min(items.len());
        let mut page = json!({ "items": items[first.min(last)..last] });
        if last < items.len() {
            page["nextPageToken"] = last.to_string().into();
        } else {
            page["nextSyncToken"] = format!("sync-{}", self.change).into();
        }
        answer(200, &page.to_string())
    }

    /// The change a sync token saw up to; none for one run out.
    fn token(&self, token: &str) -> Option<u64> {
        token.strip_prefix("sync-")?.parse().ok().filter(|change| *change >= self.forgotten)
    }

    fn insert(&mut self, calendar: &str, body: Value) -> Response {
        let Some(id) = body["id"].as_str().map(str::to_owned) else { return answer(400, "{}") };
        if !self.events.contains_key(calendar) {
            return answer(404, "{}");
        }
        if self.find(calendar, &id).is_some() {
            return answer(409, r#"{"error":{"code":409,"message":"The requested identifier already exists."}}"#);
        }
        let mut event = without_nulls(body);
        event["status"] = event.get("status").cloned().unwrap_or("confirmed".into());
        event["iCalUID"] = format!("{id}@google.com").into();
        event["htmlLink"] = format!("https://www.google.com/calendar/event?eid={id}").into();
        event["organizer"] = json!({ "email": calendar, "self": true });
        event["creator"] = json!({ "email": calendar, "self": true });
        make_call(&mut event);
        self.keep(calendar, event, None)
    }

    fn patch(&mut self, calendar: &str, id: &str, body: Value, version: Option<&str>) -> Response {
        if self.find(calendar, id).is_none()
            && let Some((series, key)) = id.rsplit_once('_')
            && let Some(instance) = self.made_instance(calendar, series, key)
        {
            self.keep(calendar, instance, None);
        }
        let Some(kept) = self.find(calendar, id) else { return answer(404, "{}") };
        if version.is_some_and(|version| kept.resource["etag"] != version) {
            return answer(412, r#"{"error":{"code":412,"message":"Precondition Failed"}}"#);
        }
        if kept.resource["status"] == "cancelled" && body.get("status").is_none() {
            return answer(410, r#"{"error":{"code":410,"message":"Resource has been deleted"}}"#);
        }
        let mut event = kept.resource.clone();
        let mut body = body;
        if body["attendeesOmitted"] == true {
            // Only the guests named change, and only their answers.
            let named = body["attendees"].as_array().cloned().unwrap_or_default();
            for guest in event["attendees"].as_array_mut().into_iter().flatten() {
                if let Some(answer) = named.iter().find(|named| named["email"] == guest["email"]) {
                    guest["responseStatus"] = answer["responseStatus"].clone();
                    guest["comment"] = answer["comment"].clone();
                }
            }
            body = Value::Object(Map::new());
        }
        merge(&mut event, body);
        let mut event = without_nulls(event);
        make_call(&mut event);
        self.keep(calendar, event, None)
    }

    fn delete(&mut self, calendar: &str, id: &str) -> Response {
        if self.find(calendar, id).is_none()
            && let Some((series, key)) = id.rsplit_once('_')
            && let Some(instance) = self.made_instance(calendar, series, key)
        {
            self.keep(calendar, instance, None);
        }
        let Some(kept) = self.find(calendar, id) else { return answer(404, "{}") };
        if kept.resource["status"] == "cancelled" {
            return answer(410, r#"{"error":{"code":410,"message":"Resource has been deleted"}}"#);
        }
        let changed = self.next_change();
        for kept in self.events.get_mut(calendar).into_iter().flatten() {
            // A series deleted takes its instances with it.
            if kept.resource["id"] == id || kept.resource["recurringEventId"] == id {
                kept.resource["status"] = "cancelled".into();
                kept.changed = changed;
            }
        }
        Response { status: 204, content_type: None, retry_after: None, body: Vec::new() }
    }

    fn move_event(&mut self, calendar: &str, id: &str, destination: &str) -> Response {
        let Some(kept) = self.find(calendar, id).filter(|kept| kept.resource["status"] != "cancelled") else {
            return answer(404, "{}");
        };
        if !self.events.contains_key(destination) {
            return answer(404, "{}");
        }
        let mut moved = kept.resource.clone();
        moved["organizer"] = json!({ "email": destination, "self": true });
        let changed = self.next_change();
        if let Some(kept) = self.find_mut(calendar, id) {
            kept.resource["status"] = "cancelled".into();
            kept.changed = changed;
        }
        self.keep(destination, moved, Some(changed))
    }

    /// Puts the calendar `body` names on the list, as `body` says: one shared with the account, or
    /// one it took off. One on it already is a conflict.
    fn subscribe(&mut self, body: Value) -> Response {
        let id = body["id"].as_str().unwrap_or_default().to_owned();
        let changed = self.next_change();
        if let Some(kept) = self.calendars.iter_mut().find(|kept| kept.resource["id"] == id.as_str()) {
            if kept.resource["deleted"] != true {
                return answer(409, r#"{"error":{"code":409,"message":"Already Exists"}}"#);
            }
            merge(&mut kept.resource, json!({ "deleted": null }));
            merge(&mut kept.resource, body);
            kept.changed = changed;
            return answer(200, &kept.resource.to_string());
        }
        let Some(at) = self.shared.iter().position(|entry| entry["id"] == id.as_str()) else {
            return answer(404, r#"{"error":{"code":404,"message":"Not Found"}}"#);
        };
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
            return answer(404, "{}");
        };
        kept.resource["deleted"] = true.into();
        kept.changed = changed;
        answer(204, "")
    }

    fn patch_calendar(&mut self, id: &str, body: Value) -> Response {
        let changed = self.next_change();
        let Some(kept) = self.calendars.iter_mut().find(|kept| kept.resource["id"] == id) else {
            return answer(404, "{}");
        };
        merge(&mut kept.resource, body);
        kept.changed = changed;
        answer(200, &kept.resource.to_string())
    }

    /// The instance of `series` its series puts at `original`: its own copy, or the series' made
    /// there.
    fn instance(&self, calendar: &str, series: &str, original: &str) -> Option<Value> {
        let start = original_start(original)?;
        let own = self.events.get(calendar)?.iter().find(|kept| {
            kept.resource["recurringEventId"] == series
                && original_start_of(&kept.resource["originalStartTime"]).is_some_and(|at| at == start)
        });
        own.map(|kept| kept.resource.clone()).or_else(|| self.made_instance(calendar, series, &start.key()))
    }

    /// The instance `series` makes at the start `key` names, as Google Calendar names it.
    fn made_instance(&self, calendar: &str, series: &str, key: &str) -> Option<Value> {
        let master = &self.find(calendar, series).filter(|kept| kept.resource.get("recurrence").is_some())?.resource;
        let start = InstanceStart::from_key(key)?;
        let mut instance = master.clone();
        let object = instance.as_object_mut()?;
        object.remove("recurrence");
        object.insert("id".to_owned(), format!("{series}_{key}").into());
        object.insert("recurringEventId".to_owned(), series.into());
        let (when, length) = match (start, bounds(master)) {
            (InstanceStart::Day(day), _) => (json!({ "date": day.to_string() }), None),
            (InstanceStart::At(at), (Some(first), Some(end))) => {
                (json!({ "dateTime": at.to_string() }), Some(end.duration_since(first)))
            }
            (InstanceStart::At(at), _) => (json!({ "dateTime": at.to_string() }), None),
        };
        object.insert("originalStartTime".to_owned(), when.clone());
        object.insert("start".to_owned(), when.clone());
        let end = match (start, length) {
            (InstanceStart::At(at), Some(length)) => json!({ "dateTime": at.saturating_add(length).ok()?.to_string() }),
            (InstanceStart::Day(day), _) => json!({ "date": day.tomorrow().ok()?.to_string() }),
            _ => when,
        };
        object.insert("end".to_owned(), end);
        Some(instance)
    }

    /// Keeps `event` on `calendar` as changed now (or in `changed`), with a new version: what
    /// Google Calendar answers.
    fn keep(&mut self, calendar: &str, mut event: Value, changed: Option<u64>) -> Response {
        let changed = changed.unwrap_or_else(|| self.next_change());
        event["etag"] = format!("\"{changed}\"").into();
        event["updated"] = Timestamp::from_second(1_800_000_000 + changed as i64).unwrap().to_string().into();
        let events = self.events.entry(calendar.to_owned()).or_default();
        events.retain(|kept| kept.resource["id"] != event["id"]);
        events.push(Kept { resource: event.clone(), changed });
        answer(200, &event.to_string())
    }
}

/// Whether `event` holds each of `words`, lower case, in its title, place, details or people.
fn holds(event: &Value, words: &[String]) -> bool {
    let people = event["attendees"].as_array().into_iter().flatten().chain([&event["organizer"]]);
    let text = ["summary", "location", "description"]
        .iter()
        .map(|name| &event[*name])
        .chain(people.flat_map(|person| [&person["email"], &person["displayName"]]))
        .filter_map(Value::as_str)
        .collect::<Vec<_>>()
        .join("\n")
        .to_lowercase();
    words.iter().all(|word| text.contains(word.as_str()))
}

/// When `event` starts and ends, its days from their midnights in UTC.
fn bounds(event: &Value) -> (Option<Timestamp>, Option<Timestamp>) {
    let at = |when: &Value| {
        when["dateTime"].as_str().and_then(|at| at.parse().ok()).or_else(|| {
            let day: jiff::civil::Date = when["date"].as_str()?.parse().ok()?;
            day.to_zoned(jiff::tz::TimeZone::UTC).ok().map(|zoned| zoned.timestamp())
        })
    };
    (at(&event["start"]), at(&event["end"]))
}

/// The instance start `original` names: a date, or a moment.
fn original_start(original: &str) -> Option<InstanceStart> {
    original.parse().map(InstanceStart::Day).ok().or_else(|| original.parse::<Timestamp>().ok().map(InstanceStart::At))
}

fn original_start_of(when: &Value) -> Option<InstanceStart> {
    when["date"].as_str().or_else(|| when["dateTime"].as_str()).and_then(original_start)
}

/// A Google Meet call asked for, made at once.
fn make_call(event: &mut Value) {
    let Some(request) = event.pointer("/conferenceData/createRequest").cloned() else { return };
    if request.pointer("/status/statusCode").is_some() {
        return;
    }
    let id = request["requestId"].as_str().unwrap_or("call").to_owned();
    event["conferenceData"] = json!({
        "createRequest": { "requestId": id, "conferenceSolutionKey": { "type": "hangoutsMeet" },
                           "status": { "statusCode": "success" } },
        "entryPoints": [{ "entryPointType": "video", "uri": format!("https://meet.google.com/{id}"), "label": format!("meet.google.com/{id}") }],
        "conferenceSolution": { "key": { "type": "hangoutsMeet" }, "name": "Google Meet" },
        "conferenceId": id,
    });
}

/// `patch` merged into `into`: `null` takes a field away, an object merges into the object there,
/// anything else takes the place of what was there.
fn merge(into: &mut Value, patch: Value) {
    let (Some(into), Value::Object(patch)) = (into.as_object_mut(), patch) else { return };
    for (name, value) in patch {
        match value {
            Value::Null => {
                into.remove(&name);
            }
            Value::Object(_) if into.get(&name).is_some_and(Value::is_object) => {
                if let Some(there) = into.get_mut(&name) {
                    merge(there, value);
                }
            }
            value => {
                into.insert(name, value);
            }
        }
    }
}

/// `value` without the fields that are `null`, as Google Calendar keeps what it is written.
fn without_nulls(value: Value) -> Value {
    match value {
        Value::Object(fields) => Value::Object(
            fields
                .into_iter()
                .filter(|(_, value)| !value.is_null())
                .map(|(name, value)| (name, without_nulls(value)))
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.into_iter().map(without_nulls).collect()),
        value => value,
    }
}

fn decode(text: &str) -> String {
    percent_decode_str(text).decode_utf8_lossy().into_owned()
}
