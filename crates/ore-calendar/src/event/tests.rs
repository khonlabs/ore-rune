use jiff::Timestamp;
use jiff::tz::TimeZone;
use ore_core::document::Href;

use super::{
    Attendee, Conference, EntryKind, EntryPoint, Event, EventId, Person, Reminder, Reminders, Response, Series,
    new_event_id,
};
use crate::calendar::CalendarId;
use crate::recurrence::Recurrence;
use crate::time::{EventTime, InstanceStart};

const WORK: CalendarId = CalendarId(1);

fn at(text: &str) -> Timestamp {
    text.parse().unwrap()
}

fn meeting() -> Event {
    let mut event = Event::new(
        WORK,
        "abc",
        EventTime::timed(at("2026-12-07T02:00:00Z"), at("2026-12-07T03:00:00Z"), Some("Asia/Bangkok")),
    );
    event.organizer = Some(Person { email: Some("ploy@example.com".to_owned()), ..Person::default() });
    event.attendees = vec![
        Attendee { is_self: true, ..Attendee::new("me@example.com") },
        Attendee::new("nok@example.com"),
        Attendee { resource: true, ..Attendee::new("room-4@example.com") },
    ];
    event
}

#[test]
fn an_instance_is_the_same_event_whether_its_series_makes_it_or_it_has_a_row_of_its_own() {
    let mut series = meeting();
    series.series = Series::Recurring(Recurrence { lines: vec!["RRULE:FREQ=WEEKLY".to_owned()] });
    assert_eq!(series.id(), EventId { calendar: WORK, event: "abc".to_owned(), instance: None });
    let start = InstanceStart::At(at("2026-12-14T02:00:00Z"));
    let row = series.instance_row(start, &TimeZone::get("Asia/Bangkok").unwrap());
    assert_eq!(row.id(), EventId { calendar: WORK, event: "abc".to_owned(), instance: Some(start) });
    assert_eq!(row.remote, "", "its calendar names it later");
    assert_eq!(row.series_remote(), Some("abc"));
    assert_eq!(row.time.instance_start(), start);
}

#[test]
fn the_calendar_answers_an_invitation_someone_else_sent() {
    let invited = meeting();
    assert!(!invited.is_organizer());
    assert_eq!(invited.my_response(), Some(Response::NeedsAction));
    let guests: Vec<&str> = invited.guests().map(|guest| guest.email.as_str()).collect();
    assert_eq!(guests, ["nok@example.com"], "neither the calendar nor the room");
    let accepted = invited.responding(Response::Accepted, Some("See you".to_owned()));
    assert_eq!(accepted.my_response(), Some(Response::Accepted));
    assert_eq!(accepted.self_attendee().unwrap().comment.as_deref(), Some("See you"));

    let own = Event { organizer: None, ..meeting() };
    assert!(own.is_organizer());
    assert_eq!(own.my_response(), None, "nobody invited the calendar to its own event");
}

#[test]
fn reminders_are_the_events_own_or_its_calendars_for_events_at_a_time_of_day() {
    let defaults = [Reminder::popup(10)];
    assert_eq!(Reminders::CalendarDefault.effective(&defaults, false), defaults);
    assert!(Reminders::CalendarDefault.effective(&defaults, true).is_empty());
    let own = Reminders::Own(vec![Reminder::popup(99_999)]);
    assert_eq!(own.effective(&defaults, true), [Reminder::popup(Reminder::LONGEST_MINUTES)]);
}

#[test]
fn a_call_is_joined_only_at_its_web_address() {
    let call = |uri: &str| Conference {
        entry_points: vec![EntryPoint { kind: EntryKind::Video, uri: uri.to_owned(), label: None, code: None }],
        ..Conference::new_google_meet("r1")
    };
    let meet = call("https://meet.google.com/abc-defg-hij").video_link();
    assert_eq!(meet.as_ref().map(Href::as_str), Some("https://meet.google.com/abc-defg-hij"));
    for elsewhere in ["file:///etc/passwd", "smb://share/folder", "javascript:alert(1)", "mailto:a@b.example"] {
        assert_eq!(call(elsewhere).video_link(), None, "{elsewhere}");
    }
    let call = Conference {
        entry_points: vec![
            EntryPoint {
                kind: EntryKind::Phone,
                uri: "tel:+1-555".to_owned(),
                label: None,
                code: Some("1234".to_owned()),
            },
            EntryPoint { kind: EntryKind::Video, uri: "zoommtg://join".to_owned(), label: None, code: None },
        ],
        ..Conference::new_google_meet("r1")
    };
    assert_eq!(call.video_link(), None, "an app's own scheme isn't opened");
    assert_eq!(call.phone_entry_points().count(), 1);
}

#[test]
fn event_ids_made_here_are_26_base32hex_digits() {
    assert_eq!(new_event_id(0), "0".repeat(26));
    let id = new_event_id(u128::MAX);
    assert_eq!(id.len(), 26);
    assert!(id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'v').contains(&b)));
    assert_ne!(new_event_id(1), new_event_id(2));
}
