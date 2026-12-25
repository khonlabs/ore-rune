//! A calendar's events as Google Calendar in memory keeps them: an instance a series makes has the
//! id `<series>_<start>` and no row of its own until it is changed or cancelled, a patch merges into
//! what is there, and a search (`q`) finds the events that hold each word, without regard to case, in
//! their title, place, details or people.
//!
//! A change to a series reaches its instances with rows of their own: one the series still puts where
//! it did takes the fields changed, its time too unless it was moved by hand, and one it no longer
//! does is let go of. An event deleted keeps what it was, cancelled, to be put back. What else is
//! cancelled keeps no more than Google promises: an instance, whose it is and where its series put
//! it; one let go of, or an event moved away, on the calendar it left, only its id.

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use ore_calendar::{InstanceStart, Recurrence, Window};
use ore_net::Response;
use serde_json::{Map, Value, json};

use super::{GoogleCalendar, Kept, State, checks, not_found};
use crate::google::testing::{answer, nothing, refusing};
use crate::web::testing::Query;

impl GoogleCalendar {
    /// Puts `event` on `calendar` as it is, as someone else would, or changes it to it: one with no
    /// end lasts a day, or no time.
    pub fn put(&self, calendar: &str, mut event: Value) {
        let mut state = self.lock();
        if event.get("status").is_none() {
            event["status"] = "confirmed".into();
        }
        if event.get("end").is_none()
            && let Some(start) = event.get("start").cloned()
        {
            let day: Option<jiff::civil::Date> = start["date"].as_str().and_then(|day| day.parse().ok());
            event["end"] = match day.and_then(|day| day.tomorrow().ok()) {
                Some(next) => json!({ "date": next.to_string() }),
                None => start,
            };
        }
        state.keep(calendar, event, None);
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
}

impl State {
    fn find(&self, calendar: &str, id: &str) -> Option<&Kept> {
        self.events.get(calendar)?.iter().find(|kept| kept.resource["id"] == id)
    }

    /// The event `id` on `calendar` as it stands: its own row, or the instance its series makes, which
    /// a row its series let go of leaves to it.
    fn standing(&self, calendar: &str, id: &str) -> Option<Value> {
        let own = self.find(calendar, id).map(|kept| kept.resource.clone());
        let made = || {
            let (series, key) = id.rsplit_once('_')?;
            self.made_instance(calendar, series, InstanceStart::from_key(key)?)
        };
        match own {
            Some(own) if own["status"] != "cancelled" || own.get("recurringEventId").is_some() => Some(own),
            own => made().or(own),
        }
    }

    /// Whether `calendar` is shared with the account for its free and busy times alone.
    fn is_free_busy(&self, calendar: &str) -> bool {
        let entry = self.calendars.iter().find(|kept| kept.resource["id"] == calendar);
        entry.is_some_and(|entry| entry.resource["accessRole"] == "freeBusyReader")
    }

    /// Why the account may not change `calendar`'s events; none when it may.
    fn read_only(&self, calendar: &str) -> Option<Response> {
        if !self.events.contains_key(calendar) {
            return Some(not_found());
        }
        let entry = self.calendars.iter().find(|kept| kept.resource["id"] == calendar)?;
        let role = entry.resource["accessRole"].as_str().unwrap_or_default();
        let message = "You need to have writer access to this calendar.";
        (!["owner", "writer", "writerWithoutPrivateAccess"].contains(&role))
            .then(|| refusing(403, "requiredAccessLevel", message))
    }

    pub(super) fn list_events(&self, calendar: &str, query: &Query) -> Response {
        let Some(events) = self.events.get(calendar) else { return not_found() };
        let since = match self.since(query, &["timeMin", "timeMax", "q", "orderBy", "updatedMin", "iCalUID"]) {
            Ok(since) => since,
            Err(refused) => return refused,
        };
        let moment = |name: &str| query.get(name).and_then(|at| at.parse::<Timestamp>().ok());
        let (from, until) = (moment("timeMin"), moment("timeMax"));
        let shared: Vec<Kept>;
        let events = if self.is_free_busy(calendar) {
            shared = busy_times(events, until);
            &shared
        } else {
            events
        };
        if from.zip(until).is_some_and(|(from, until)| from >= until) {
            return refusing(400, "timeRangeEmpty", "The specified time range is empty.");
        }
        let words: Vec<String> =
            query.get("q").map_or_else(Vec::new, |q| q.split_whitespace().map(str::to_lowercase).collect());
        self.page(query, events, |kept| {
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
        })
    }

    pub(super) fn get_event(&self, calendar: &str, id: &str) -> Response {
        self.standing(calendar, id).map_or_else(not_found, |event| answer(200, &event.to_string()))
    }

    pub(super) fn insert(&mut self, calendar: &str, body: Value) -> Response {
        if let Some(refused) = self.read_only(calendar) {
            return refused;
        }
        let Some(id) = body["id"].as_str().map(str::to_owned) else {
            return refusing(400, "required", "Missing resource id.");
        };
        if self.find(calendar, &id).is_some() {
            return refusing(409, "duplicate", "The requested identifier already exists.");
        }
        let mut event = without_nulls(body);
        event["status"] = event.get("status").cloned().unwrap_or("confirmed".into());
        event["iCalUID"] = format!("{id}@google.com").into();
        event["htmlLink"] = format!("https://www.google.com/calendar/event?eid={id}").into();
        event["organizer"] = json!({ "email": calendar, "self": true });
        event["creator"] = json!({ "email": calendar, "self": true });
        if let Some(refused) = checks::made(&event).or_else(|| checks::kept(&event, self.is_primary(calendar))) {
            return refused;
        }
        make_call(&mut event);
        self.keep(calendar, event, None)
    }

    pub(super) fn patch(&mut self, calendar: &str, id: &str, body: Value, version: Option<&str>) -> Response {
        if let Some(refused) = self.read_only(calendar) {
            return refused;
        }
        let Some(standing) = self.standing(calendar, id) else { return not_found() };
        if version.is_some_and(|version| standing["etag"] != version) {
            return refusing(412, "conditionNotMet", "Precondition Failed");
        }
        if standing["status"] == "cancelled" && body.get("status").is_none() {
            return deleted();
        }
        if body.get("eventType").is_some_and(|kind| *kind != standing["eventType"]) {
            return refusing(400, "eventTypeRestriction", "Event type cannot be changed.");
        }
        let mut event = standing.clone();
        if body["attendeesOmitted"] == true {
            answer_as_guests(&mut event, &body["attendees"]);
        } else {
            merge(&mut event, body.clone());
        }
        let mut event = without_nulls(event);
        // One whose rules were all taken away happens once.
        if event["recurrence"].as_array().is_some_and(Vec::is_empty) {
            merge(&mut event, json!({ "recurrence": null }));
        }
        if let Some(refused) = checks::kept(&event, self.is_primary(calendar)) {
            return refused;
        }
        make_call(&mut event);
        self.change_instances(calendar, &standing, &event, &body);
        self.keep(calendar, event, None)
    }

    /// Has the instances with rows of their own of the series `before` go with `body`, what changed
    /// it into `after`.
    fn change_instances(&mut self, calendar: &str, before: &Value, after: &Value, body: &Value) {
        let changed = self.next_change();
        let instances = self.events.get_mut(calendar).into_iter().flatten();
        for kept in instances.filter(|kept| kept.resource["recurringEventId"] == before["id"]) {
            let Some(start) = original_start(&kept.resource) else { continue };
            match (instance_of(before, start), instance_of(after, start)) {
                (_, None) => kept.resource = gone(&kept.resource),
                _ if kept.resource["status"] == "cancelled" => continue,
                (was, Some(is)) => change_instance(&mut kept.resource, was.as_ref(), &is, body),
            }
            stamp(kept, changed);
        }
    }

    pub(super) fn delete(&mut self, calendar: &str, id: &str) -> Response {
        if let Some(refused) = self.read_only(calendar) {
            return refused;
        }
        let Some(event) = self.standing(calendar, id) else { return not_found() };
        if event["status"] == "cancelled" {
            return deleted();
        }
        // An instance its series makes gets a row of its own, to keep the series from making it.
        self.keep(calendar, event, None);
        self.cancel(calendar, id);
        nothing(204)
    }

    /// Cancels the event `id` on `calendar`, which keeps what it was; a series lets its instances go.
    fn cancel(&mut self, calendar: &str, id: &str) {
        let changed = self.next_change();
        for kept in self.events.get_mut(calendar).into_iter().flatten() {
            if kept.resource["recurringEventId"] == id {
                kept.resource = gone(&kept.resource);
            } else if kept.resource["id"] == id {
                match kept.resource.get("recurringEventId") {
                    Some(_) => kept.resource = promised(&kept.resource),
                    None => kept.resource["status"] = "cancelled".into(),
                }
            } else {
                continue;
            }
            stamp(kept, changed);
        }
    }

    /// Moves the event `id` with its instances from `calendar`, which organizes it, to
    /// `destination`, leaving it cancelled where it was.
    pub(super) fn move_event(&mut self, calendar: &str, id: &str, destination: &str) -> Response {
        if let Some(refused) = self.read_only(calendar).or_else(|| self.read_only(destination)) {
            return refused;
        }
        let Some(event) = self.standing(calendar, id).filter(|event| event["status"] != "cancelled") else {
            return not_found();
        };
        if event.get("recurringEventId").is_some() {
            return refusing(400, "cannotChangeOrganizerOfInstance", "Cannot change the organizer of an instance.");
        }
        if event.get("eventType").is_some_and(|kind| *kind != "default") {
            return refusing(400, "eventTypeRestriction", "Only default events can be moved.");
        }
        if event["organizer"].get("self").is_some_and(|organizes| *organizes != true) {
            return refusing(
                403,
                "forbiddenForNonOrganizer",
                "Shared properties can only be changed by the organizer.",
            );
        }
        let family = self.events.get(calendar).into_iter().flatten().map(|kept| kept.resource.clone());
        let family: Vec<Value> = family.filter(|event| event["id"] == id || event["recurringEventId"] == id).collect();
        self.cancel(calendar, id);
        let left = gone(&event);
        let changed = self.change;
        self.keep(calendar, left, Some(changed));
        for mut event in family {
            event["organizer"] = json!({ "email": destination, "self": true });
            self.keep(destination, event, Some(changed));
        }
        self.get_event(destination, id)
    }

    /// The instances of `series` that `query` asks for: the one the series puts at its original
    /// start, as it was changed on its own or as the series makes it.
    pub(super) fn instances(&self, calendar: &str, series: &str, query: &Query) -> Response {
        if self.find(calendar, series).is_none() {
            return not_found();
        }
        let start = query.get("originalStart").and_then(start_named);
        let instance = start.and_then(|start| {
            let mut events = self.events.get(calendar)?.iter().map(|kept| &kept.resource);
            let own = events.find(|event| {
                event["recurringEventId"] == series && original_start(event).is_some_and(|original| original == start)
            });
            own.cloned().or_else(|| self.made_instance(calendar, series, start))
        });
        let shown = instance.filter(|instance| {
            instance["status"] != "cancelled" || query.get("showDeleted").is_some_and(|show| show == "true")
        });
        answer(200, &json!({ "items": Vec::from_iter(shown) }).to_string())
    }

    /// The instance `series` makes at `start`; none when it makes none there.
    fn made_instance(&self, calendar: &str, series: &str, start: InstanceStart) -> Option<Value> {
        let master = &self.find(calendar, series).filter(|kept| kept.resource["status"] != "cancelled")?.resource;
        instance_of(master, start)
    }

    /// Keeps `event` on `calendar` in its place there, as changed now (or in `changed`), with a new
    /// version: what Google Calendar answers.
    fn keep(&mut self, calendar: &str, event: Value, changed: Option<u64>) -> Response {
        let changed = changed.unwrap_or_else(|| self.next_change());
        let mut kept = Kept { resource: event, changed };
        stamp(&mut kept, changed);
        let said = answer(200, &kept.resource.to_string());
        let events = self.events.entry(calendar.to_owned()).or_default();
        match events.iter_mut().find(|there| there.resource["id"] == kept.resource["id"]) {
            Some(there) => *there = kept,
            None => events.push(kept),
        }
        said
    }

    fn is_primary(&self, calendar: &str) -> bool {
        self.calendars.iter().any(|kept| kept.resource["id"] == calendar && kept.resource["primary"] == true)
    }
}

/// What a calendar shared for its free and busy times shows of `events`: when, and no more. Each time a
/// series takes is an event of its own, up to `until`, or for years when that isn't said.
fn busy_times(events: &[Kept], until: Option<Timestamp>) -> Vec<Kept> {
    let until = until.unwrap_or_else(|| Timestamp::from_second(2_100_000_000).unwrap());
    let ever = Window::new(Timestamp::from_second(0).unwrap(), until);
    let taken = |kept: &Kept| -> Vec<Value> {
        let event = &kept.resource;
        match (recurrence_of(event), start_of(&event["start"])) {
            (Some(recurrence), Some(first)) if event["status"] != "cancelled" => {
                let starts = recurrence.starts(first, &zone_of(event), SignedDuration::ZERO, ever).into_iter();
                starts.filter_map(|start| instance_of(event, start)).collect()
            }
            _ => vec![event.clone()],
        }
    };
    let shows = |event: Value, changed| {
        let names = ["id", "status", "etag", "updated", "start", "end"].into_iter();
        let kept = names.filter_map(|name| Some((name.to_owned(), event.get(name)?.clone())));
        Kept { resource: Value::Object(kept.collect()), changed }
    };
    events.iter().flat_map(|kept| taken(kept).into_iter().map(|event| shows(event, kept.changed))).collect()
}

/// Notes that `kept` changed in `changed`: its version, and when.
fn stamp(kept: &mut Kept, changed: u64) {
    kept.changed = changed;
    kept.resource["etag"] = format!("\"{changed}\"").into();
    kept.resource["updated"] = Timestamp::from_second(1_800_000_000 + changed as i64).unwrap().to_string().into();
}

fn deleted() -> Response {
    refusing(410, "deleted", "Resource has been deleted")
}

/// Gives the guests of `event` that `named` names the answers it gives them, the rest of the list left
/// as it is.
fn answer_as_guests(event: &mut Value, named: &Value) {
    let named = named.as_array().map(Vec::as_slice).unwrap_or_default();
    for guest in event["attendees"].as_array_mut().into_iter().flatten() {
        if let Some(answer) = named.iter().find(|named| named["email"] == guest["email"]) {
            guest["responseStatus"] = answer["responseStatus"].clone();
            guest["comment"] = answer["comment"].clone();
        }
    }
}

/// Has `instance`, a row of its own, go with `body`, a change to its series, which put it as `was`
/// says before and does as `is` says now.
fn change_instance(instance: &mut Value, was: Option<&Value>, is: &Value, body: &Value) {
    if body["attendeesOmitted"] == true {
        return answer_as_guests(instance, &body["attendees"]);
    }
    let is_own = |name: &str| ["id", "status", "start", "end", "recurrence", "attendees"].contains(&name);
    let changed = body.as_object().into_iter().flatten().filter(|(name, _)| !is_own(name));
    let taken: Map<String, Value> =
        changed.map(|(name, _)| (name.clone(), is.get(name).cloned().unwrap_or(Value::Null))).collect();
    merge(instance, taken.into());
    if body.get("attendees").is_some() {
        invite(instance, was, is);
    }
    let length = |event: &Value| bounds(event).0.zip(bounds(event).1).map(|(start, end)| end.duration_since(start));
    if was.is_some_and(|was| bounds(instance) == bounds(was)) {
        merge(instance, json!({ "start": is["start"], "end": is["end"] }));
    } else if was.is_none_or(|was| length(was) != length(is))
        && instance["start"]["date"].is_string() == is["start"]["date"].is_string()
        && let (Some(start), Some(length)) = (start_of(&instance["start"]), length(is))
    {
        instance["end"] = ends(is, start, length);
    }
}

/// Invites to `instance` whom its series invites as `is` says and didn't as `was` did, and no longer
/// whom it no longer does.
fn invite(instance: &mut Value, was: Option<&Value>, is: &Value) {
    let guests = |event: &Value| event["attendees"].as_array().cloned().unwrap_or_default();
    let has = |guests: &[Value], guest: &Value| guests.iter().any(|there| there["email"] == guest["email"]);
    let (before, after) = (was.map(guests).unwrap_or_default(), guests(is));
    let mut invited = guests(instance);
    invited.retain(|guest| has(&after, guest) || !has(&before, guest));
    let added: Vec<Value> = after.into_iter().filter(|guest| !has(&before, guest) && !has(&invited, guest)).collect();
    invited.extend(added);
    instance["attendees"] = invited.into();
}

/// All that is left of `event` once its calendar has it no more.
fn gone(event: &Value) -> Value {
    json!({ "id": event["id"], "status": "cancelled" })
}

/// What Google promises of `event`, an instance cancelled on its own.
fn promised(event: &Value) -> Value {
    let mut left = gone(event);
    left["recurringEventId"] = event["recurringEventId"].clone();
    left["originalStartTime"] = event["originalStartTime"].clone();
    left
}

/// The instance the series `master` puts at `start`, none when it puts none there.
fn instance_of(master: &Value, start: InstanceStart) -> Option<Value> {
    if !makes(master, start) {
        return None;
    }
    let (first, end) = bounds(master);
    let starts = when(master, start);
    let mut instance = master.clone();
    let object = instance.as_object_mut()?;
    object.remove("recurrence");
    object.insert("id".to_owned(), format!("{}_{}", master["id"].as_str()?, start.key()).into());
    object.insert("recurringEventId".to_owned(), master["id"].clone());
    object.insert("originalStartTime".to_owned(), starts.clone());
    object.insert("start".to_owned(), starts);
    object.insert("end".to_owned(), ends(master, start, end?.duration_since(first?)));
    Some(instance)
}

/// `at`, written in the zone of `master`.
fn when(master: &Value, at: InstanceStart) -> Value {
    match at {
        InstanceStart::At(at) => {
            without_nulls(json!({ "dateTime": at.to_string(), "timeZone": master["start"]["timeZone"] }))
        }
        InstanceStart::Day(day) => json!({ "date": day.to_string() }),
    }
}

/// When an event of `master` that starts at `start` and takes `length` ends.
fn ends(master: &Value, start: InstanceStart, length: SignedDuration) -> Value {
    when(
        master,
        match start {
            InstanceStart::At(at) => InstanceStart::At(at + length),
            InstanceStart::Day(day) => InstanceStart::Day(day + length),
        },
    )
}

/// Whether the series `master` has an instance at `start`.
fn makes(master: &Value, start: InstanceStart) -> bool {
    let (Some(recurrence), Some(first)) = (recurrence_of(master), start_of(&master["start"])) else { return false };
    let zone = zone_of(master);
    let at = start.first_moment(&zone);
    let around = Window::new(at, at + SignedDuration::from_secs(1));
    recurrence.starts(first, &zone, SignedDuration::ZERO, around).contains(&start)
}

/// How `event` repeats, when it does.
fn recurrence_of(event: &Value) -> Option<Recurrence> {
    let lines = event["recurrence"].as_array()?.iter().filter_map(Value::as_str);
    Some(Recurrence { lines: lines.map(str::to_owned).collect() }).filter(|recurrence| !recurrence.lines.is_empty())
}

/// The zone `event` counts in.
fn zone_of(event: &Value) -> TimeZone {
    event["start"]["timeZone"].as_str().and_then(|zone| TimeZone::get(zone).ok()).unwrap_or(TimeZone::UTC)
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
pub(super) fn bounds(event: &Value) -> (Option<Timestamp>, Option<Timestamp>) {
    let at = |when: &Value| start_of(when).map(|start| start.first_moment(&TimeZone::UTC));
    (at(&event["start"]), at(&event["end"]))
}

/// The day or moment `when` says.
fn start_of(when: &Value) -> Option<InstanceStart> {
    when["date"].as_str().or_else(|| when["dateTime"].as_str()).and_then(start_named)
}

/// The start `text` names: a moment, or a date, which is all of a moment that a date's reading takes.
fn start_named(text: &str) -> Option<InstanceStart> {
    text.parse().map(InstanceStart::At).ok().or_else(|| text.parse().map(InstanceStart::Day).ok())
}

/// Where the series of `event`, an instance, put it.
fn original_start(event: &Value) -> Option<InstanceStart> {
    start_of(&event["originalStartTime"])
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
pub(super) fn merge(into: &mut Value, patch: Value) {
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
        Value::Object(fields) => {
            let kept = fields.into_iter().filter(|(_, value)| !value.is_null());
            Value::Object(kept.map(|(name, value)| (name, without_nulls(value))).collect::<Map<_, _>>())
        }
        Value::Array(items) => Value::Array(items.into_iter().map(without_nulls).collect()),
        value => value,
    }
}
