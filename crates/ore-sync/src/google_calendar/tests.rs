use jiff::Timestamp;
use ore_calendar::{AccessRole, CalendarId, Event, EventId, EventTime, Status, Window};
use ore_core::AccountId;
use ore_net::Method;
use serde_json::json;

use super::testing::{GoogleCalendar, session};
use super::*;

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
    assert_eq!(session.palette().unwrap().event_colors().iter().map(|(id, _)| *id).collect::<Vec<_>>(), ["1", "11"]);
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
    google.fail_next(Method::Get, 403, denied);
    let refused = session.calendars(None).unwrap_err();
    let allow = "Google didn’t let Ore see and change this account’s calendars: sign in again, and allow it.";
    assert_eq!(refused, ServerError::SignInRefused(allow.to_owned()));
    assert!(refused.stops_all());

    google.fail_next(Method::Get, 403, denied);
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
fn a_calendar_no_longer_there_is_refused() {
    let google = GoogleCalendar::new();
    let mut session = session(&google);
    let gone = Calendar::new(CalendarId(9), AccountId(1), "left@group.calendar.google.com", "Left");
    let refused = ServerError::Refused("Google Calendar no longer has the calendar “Left”.".to_owned());
    assert_eq!(session.events(&gone, &EventRead::Since(at("2025-12-06T00:00:00Z")), None).unwrap_err(), refused);
    // Read by what changed, a calendar gone is still gone, not a token run out to read it whole by.
    assert_eq!(session.events(&gone, &EventRead::Changes("s1".to_owned()), None).unwrap_err(), refused);
}
