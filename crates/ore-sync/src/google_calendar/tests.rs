use jiff::Timestamp;
use ore_calendar::busy::FreeBusy;
use ore_calendar::{AccessRole, CalendarId, Event, EventId, EventTime, Series, Status, Window};
use ore_core::AccountId;
use ore_net::Method;
use serde_json::json;

use super::testing::{GoogleCalendar, session};
use super::*;
use crate::google::testing::{answer, refusing};

const PRIMARY: &str = "me@gmail.com";

fn at(text: &str) -> Timestamp {
    text.parse().unwrap()
}

/// The account's own calendar, as the store would have it.
fn primary() -> Calendar {
    Calendar::new(CalendarId(1), AccountId(1), PRIMARY, PRIMARY)
}

fn timed(id: &str, start: &str, end: &str) -> serde_json::Value {
    json!({ "id": id, "status": "confirmed", "summary": id, "start": { "dateTime": start }, "end": { "dateTime": end } })
}

fn page(read: EventsRead) -> (Vec<Event>, Vec<EventId>, Next) {
    match read {
        EventsRead::Page { events, removed, next } => (events, removed, next),
        EventsRead::Expired => panic!("expired"),
    }
}

fn token(next: &Next) -> String {
    match next {
        Next::End { token: Some(token) } => token.clone(),
        other => panic!("no token: {other:?}"),
    }
}

#[test]
fn the_calendar_list_is_read_whole_then_by_what_changed() {
    let google = GoogleCalendar::new();
    google.add_calendar(
        json!({ "id": "team@group.calendar.google.com", "summary": "Team", "accessRole": "writer", "selected": true }),
    );
    google.page_by(1);
    let mut session = session(&google);
    let list = session.calendars(None).unwrap();
    assert!(list.complete);
    assert_eq!(
        list.calendars.iter().map(|c| c.remote.as_str()).collect::<Vec<_>>(),
        [PRIMARY, "team@group.calendar.google.com"]
    );
    assert!(list.calendars[0].primary);
    assert_eq!(list.calendars[1].access, AccessRole::Writer);
    let first = list.token.clone().unwrap();

    google.add_calendar(
        json!({ "id": "en.th#holiday@group.v.calendar.google.com", "summary": "Holidays", "accessRole": "reader" }),
    );
    google.remove_calendar("team@group.calendar.google.com");
    let changed = session.calendars(Some(&first)).unwrap();
    assert!(!changed.complete);
    assert_eq!(
        changed.calendars.iter().map(|c| c.remote.as_str()).collect::<Vec<_>>(),
        ["en.th#holiday@group.v.calendar.google.com"]
    );
    assert_eq!(changed.removed, ["team@group.calendar.google.com"]);

    google.forget_tokens();
    let again = session.calendars(changed.token.as_deref()).unwrap();
    assert!(again.complete, "a token run out reads the list whole again");
    assert_eq!(again.calendars.len(), 2);
}

#[test]
fn colours_and_settings_come_whole() {
    let google = GoogleCalendar::new();
    google.set_settings(&[("defaultEventLength", "45"), ("autoAddHangouts", "true")]);
    let mut session = session(&google);
    assert_eq!(session.palette().unwrap().event_colors().iter().map(|color| color.id).collect::<Vec<_>>(), ["1", "11"]);
    assert_eq!(
        session.settings().unwrap(),
        Settings { default_event_minutes: 45, reminds_answered_only: false, adds_calls: true }
    );
}

#[test]
fn calendars_not_allowed_wait_for_sign_in_and_settings_not_allowed_are_gone_without() {
    let denied = r#"{"error":{"code":403,"message":"Request had insufficient authentication scopes.",
        "details":[{"@type":"type.googleapis.com/google.rpc.ErrorInfo","reason":"ACCESS_TOKEN_SCOPE_INSUFFICIENT"}]}}"#;
    let google = GoogleCalendar::new();
    let mut session = session(&google);
    google.answer_next(Method::Get, answer(403, denied));
    let refused = session.calendars(None).unwrap_err();
    let allow = "Google didn’t let Ore see and change this account’s calendars: sign in again, and allow it.";
    assert_eq!(refused, ServerError::SignInRefused(allow.to_owned()));
    assert!(refused.stops_all());

    google.answer_next(Method::Get, answer(403, denied));
    let refused = session.settings().unwrap_err();
    assert_eq!(refused, ServerError::Refused("Google didn’t let Ore see this account’s calendar settings.".to_owned()));
    assert!(!refused.stops_all(), "the calendar goes on without them");
}

#[test]
fn events_are_read_a_page_at_a_time_then_by_what_changed() {
    let google = GoogleCalendar::new();
    google.put(PRIMARY, timed("old", "2025-06-01T02:00:00Z", "2025-06-01T03:00:00Z"));
    google.put(PRIMARY, timed("review", "2026-12-07T02:00:00Z", "2026-12-07T03:00:00Z"));
    google.put(PRIMARY, timed("lunch", "2026-12-08T05:00:00Z", "2026-12-08T06:00:00Z"));
    google.put(PRIMARY, json!({ "id": "gone", "status": "cancelled" }));
    let mut session = session(&google);
    let calendar = primary();

    // A glimpse of the weeks around today ends with no token.
    let window = Window::new(at("2026-12-07T00:00:00Z"), at("2026-12-08T00:00:00Z"));
    let (events, removed, next) = page(session.events(&calendar, &EventRead::Between(window), None).unwrap());
    assert_eq!(events.iter().map(|event| event.remote.as_str()).collect::<Vec<_>>(), ["review"]);
    assert!(removed.is_empty());
    assert_eq!(next, Next::End { token: None });

    // A year back on, a page at a time, ends with a token.
    google.page_by(1);
    let since = EventRead::Since(at("2025-12-06T00:00:00Z"));
    let (events, _, next) = page(session.events(&calendar, &since, None).unwrap());
    assert_eq!(events[0].remote, "review");
    assert_eq!(events[0].calendar, calendar.id);
    let Next::Page(second) = next else { panic!("one more page") };
    let (events, _, next) = page(session.events(&calendar, &since, Some(&second)).unwrap());
    assert_eq!(events[0].remote, "lunch");
    let read = token(&next);

    // What changed since: an event changed, one deleted, an instance cancelled.
    google.put(PRIMARY, timed("review", "2026-12-07T03:00:00Z", "2026-12-07T04:00:00Z"));
    google.put(PRIMARY, json!({ "id": "lunch", "status": "cancelled" }));
    google.put(
        PRIMARY,
        json!({ "id": "standup_20261214T023000Z", "status": "cancelled", "recurringEventId": "standup",
                "originalStartTime": { "dateTime": "2026-12-14T02:30:00Z" } }),
    );
    google.page_by(10);
    let (events, removed, next) = page(session.events(&calendar, &EventRead::Changes(read), None).unwrap());
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].time, EventTime::timed(at("2026-12-07T03:00:00Z"), at("2026-12-07T04:00:00Z"), None));
    assert_eq!(events[1].status, Status::Cancelled);
    assert_eq!(removed, [EventId { calendar: calendar.id, event: "lunch".to_owned(), instance: None }]);

    google.forget_tokens();
    assert_eq!(session.events(&calendar, &EventRead::Changes(token(&next)), None).unwrap(), EventsRead::Expired);
}

#[test]
fn a_calendar_shared_for_its_busy_times_is_read_no_further_ahead_than_a_year() {
    let google = GoogleCalendar::new();
    let dana = "dana@example.com";
    google.add_calendar(json!({ "id": dana, "summary": "Dana", "accessRole": "freeBusyReader", "selected": true }));
    let mut standup = timed("standup", "2026-01-15T02:00:00Z", "2026-01-15T02:15:00Z");
    standup["recurrence"] = json!(["RRULE:FREQ=DAILY"]);
    google.put(dana, standup);
    let mut session = session(&google);
    let calendar =
        Calendar { access: AccessRole::FreeBusyReader, ..Calendar::new(CalendarId(2), AccountId(1), dana, "Dana") };

    // Google Calendar says of a series only when each of its events is, and would for years.
    let since = EventRead::Since(at("2026-01-15T00:00:00Z"));
    let (events, _, next) = page(session.events(&calendar, &since, None).unwrap());
    assert_eq!(events.len(), 2 * 365);
    assert!(events.iter().all(|event| event.series == Series::Single && event.title.is_empty()));

    // What changed since is asked for by the token it ended with.
    google.put(dana, timed("dentist", "2027-02-01T02:00:00Z", "2027-02-01T03:00:00Z"));
    let (events, _, _) = page(session.events(&calendar, &EventRead::Changes(token(&next)), None).unwrap());
    assert_eq!(events.iter().map(|event| event.remote.as_str()).collect::<Vec<_>>(), ["dentist"]);
}

#[test]
fn a_calendar_no_longer_there_is_refused() {
    let google = GoogleCalendar::new();
    let mut session = session(&google);
    let gone = Calendar::new(CalendarId(9), AccountId(1), "left@group.calendar.google.com", "Left");
    let refused = ServerError::Refused("Google Calendar no longer has the calendar “Left”.".to_owned());
    assert_eq!(session.events(&gone, &EventRead::Since(at("2025-12-06T00:00:00Z")), None).unwrap_err(), refused);
    // Read by what changed, a calendar gone is still gone, not a token run out to read it whole by.
    assert_eq!(session.events(&gone, &EventRead::Changes("s1".to_owned()), None).unwrap_err(), refused);
}

#[test]
fn a_calendar_shared_with_the_account_is_put_on_its_list_shown() {
    let google = GoogleCalendar::new();
    let team = "team@group.calendar.google.com";
    google.share(json!({ "id": team, "summary": "Team", "accessRole": "writer", "backgroundColor": "#16a765" }));
    let mut session = session(&google);
    let added = session.subscribe(team).unwrap();
    assert_eq!((added.remote.as_str(), added.summary.as_str()), (team, "Team"));
    assert_eq!(added.access, AccessRole::Writer);
    assert!(added.selected && !added.hidden, "shown with its events");
    let asked = google.asked().pop().unwrap();
    assert_eq!(asked.method, Method::Post);
    assert!(asked.url.ends_with("/users/me/calendarList?colorRgbFormat=true"));
    let listed = session.calendars(None).unwrap();
    assert!(listed.calendars.iter().any(|calendar| calendar.remote == team));
}

#[test]
fn a_calendar_on_the_list_already_is_shown_again() {
    let google = GoogleCalendar::new();
    let team = "team@group.calendar.google.com";
    google.add_calendar(json!({ "id": team, "summary": "Team", "accessRole": "reader", "hidden": true }));
    let added = session(&google).subscribe(team).unwrap();
    assert!(added.selected && !added.hidden);
    assert_eq!(google.calendar(team).unwrap()["hidden"], false);
}

#[test]
fn a_calendar_google_has_none_of_by_that_id_is_refused_for_the_person() {
    let google = GoogleCalendar::new();
    let refused = session(&google).subscribe("nobody@example.com").unwrap_err();
    assert_eq!(refused, ServerError::Refused(crate::calendar::NOT_FOUND.to_owned()));
    google.answer_next(Method::Post, refusing(503, "backendError", "Backend Error"));
    assert!(session(&google).subscribe("nobody@example.com").unwrap_err().stops_all());
}

#[test]
fn when_people_are_busy_is_asked_of_google_and_those_it_wont_say_are_unknown() {
    let google = GoogleCalendar::new();
    let ploy = "ploy@example.com";
    google.share(json!({ "id": ploy, "summary": "Ploy", "accessRole": "freeBusyReader" }));
    google.put(ploy, timed("dentist", "2026-12-07T01:30:00Z", "2026-12-07T02:30:00Z"));
    let mut reminder = timed("reminder", "2026-12-07T04:00:00Z", "2026-12-07T05:00:00Z");
    reminder["transparency"] = "transparent".into();
    google.put(ploy, reminder);
    google.put(PRIMARY, timed("review", "2026-12-07T08:00:00Z", "2026-12-07T10:00:00Z"));
    let window = Window::new(at("2026-12-07T02:00:00Z"), at("2026-12-07T09:00:00Z"));
    let people = [PRIMARY, ploy, "stranger@example.org"].map(str::to_owned).to_vec();
    let busy = session(&google).busy(&BusyQuery { people, window }).unwrap();
    let window_of = |start, end| Window::new(at(start), at(end));
    assert_eq!(busy[PRIMARY], FreeBusy::Busy(vec![window_of("2026-12-07T08:00:00Z", "2026-12-07T09:00:00Z")]));
    assert_eq!(busy[ploy], FreeBusy::Busy(vec![window_of("2026-12-07T02:00:00Z", "2026-12-07T02:30:00Z")]));
    assert_eq!(busy["stranger@example.org"], FreeBusy::Unknown);
    let asked = google.asked().pop().unwrap();
    assert_eq!((asked.method, asked.url.as_str()), (Method::Post, "https://www.googleapis.com/calendar/v3/freeBusy"));
    let body: serde_json::Value = serde_json::from_slice(&asked.body).unwrap();
    assert_eq!(body["timeMin"], "2026-12-07T02:00:00Z");
    assert_eq!(body["items"][1]["id"], ploy);
}

#[test]
fn more_people_than_google_answers_for_at_once_are_asked_in_turn() {
    let google = GoogleCalendar::new();
    let people: Vec<String> = (0..51).map(|n| format!("guest{n}@example.org")).collect();
    let window = Window::new(at("2026-12-07T02:00:00Z"), at("2026-12-07T09:00:00Z"));
    let busy = session(&google).busy(&BusyQuery { people, window }).unwrap();
    assert_eq!(busy.len(), 51);
    assert_eq!(google.asked().iter().filter(|asked| asked.url.ends_with("/freeBusy")).count(), 2);
}

#[test]
fn busy_times_not_allowed_are_refused_without_stopping_the_calendars() {
    let denied = r#"{"error":{"code":403,"message":"Request had insufficient authentication scopes.",
        "details":[{"@type":"type.googleapis.com/google.rpc.ErrorInfo","reason":"ACCESS_TOKEN_SCOPE_INSUFFICIENT"}]}}"#;
    let google = GoogleCalendar::new();
    google.answer_next(Method::Post, answer(403, denied));
    let window = Window::new(at("2026-12-07T02:00:00Z"), at("2026-12-07T09:00:00Z"));
    let query = BusyQuery { people: vec![PRIMARY.to_owned()], window };
    let refused = session(&google).busy(&query).unwrap_err();
    let allow = "Google didn’t let Ore see when people are busy: sign in again, and allow it.";
    assert_eq!(refused, ServerError::Refused(allow.to_owned()));
    assert!(!refused.stops_all());
}
