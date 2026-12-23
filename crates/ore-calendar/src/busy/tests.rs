use std::sync::Arc;

use jiff::civil::date;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};

use super::{FreeBusy, busy_times, free_slots, takes_time};
use crate::calendar::CalendarId;
use crate::event::{Attendee, Availability, Event, Kind, Person, Response, WorkPlace};
use crate::occurrence::Occurrence;
use crate::time::{EventTime, Window};

fn at(text: &str) -> Timestamp {
    text.parse().unwrap()
}

fn occurrence(event: Event) -> Occurrence {
    let time = event.time.clone();
    Occurrence::new(Arc::new(event), time, None)
}

fn timed(start: &str, end: &str) -> Event {
    Event::new(CalendarId(1), "e", EventTime::timed(at(start), at(end), None))
}

#[test]
fn events_marked_free_declined_ones_and_where_the_person_works_take_no_time() {
    let meeting = timed("2026-12-07T09:00:00Z", "2026-12-07T10:00:00Z");
    let free = Event { availability: Availability::Free, ..meeting.clone() };
    let declined = Event {
        organizer: Some(Person { email: Some("ploy@example.com".to_owned()), ..Person::default() }),
        attendees: vec![Attendee { is_self: true, response: Response::Declined, ..Attendee::new("me@example.com") }],
        ..meeting.clone()
    };
    let home = Event {
        kind: Kind::WorkingLocation(WorkPlace::Home),
        time: EventTime::day(date(2026, 12, 7)),
        ..meeting.clone()
    };
    assert!(takes_time(&meeting));
    assert!(!takes_time(&free) && !takes_time(&declined) && !takes_time(&home));
}

#[test]
fn a_moved_events_own_time_is_taken_out_of_its_guests_busy_time() {
    let busy = FreeBusy::Busy(vec![Window::new(at("2026-12-07T09:00:00Z"), at("2026-12-07T12:00:00Z"))]);
    let freed = busy.excluding(Window::new(at("2026-12-07T10:00:00Z"), at("2026-12-07T11:00:00Z")));
    assert_eq!(
        freed,
        FreeBusy::Busy(vec![
            Window::new(at("2026-12-07T09:00:00Z"), at("2026-12-07T10:00:00Z")),
            Window::new(at("2026-12-07T11:00:00Z"), at("2026-12-07T12:00:00Z")),
        ])
    );
    assert_eq!(
        FreeBusy::Unknown.excluding(Window::new(at("2026-12-07T10:00:00Z"), at("2026-12-07T11:00:00Z"))),
        FreeBusy::Unknown
    );
}

#[test]
fn free_slots_fall_on_quarter_hours_around_everyones_busy_time() {
    let nok = FreeBusy::Busy(vec![Window::new(at("2026-12-07T09:00:00Z"), at("2026-12-07T10:10:00Z"))]);
    let ploy = FreeBusy::Busy(vec![Window::new(at("2026-12-07T11:30:00Z"), at("2026-12-07T12:00:00Z"))]);
    let hour = SignedDuration::from_hours(1);
    let slots = free_slots(&[nok, ploy, FreeBusy::Unknown], date(2026, 12, 7), 9..17, hour, &TimeZone::UTC, 4, None);
    let starts: Vec<Timestamp> = slots.iter().map(|slot| slot.start).collect();
    assert_eq!(
        starts,
        ["2026-12-07T10:15:00Z", "2026-12-07T12:00:00Z", "2026-12-07T13:00:00Z", "2026-12-07T14:00:00Z"].map(at)
    );
    let late = free_slots(&[], date(2026, 12, 7), 9..17, hour, &TimeZone::UTC, 4, Some(at("2026-12-07T15:01:00Z")));
    assert_eq!(late, [Window::new(at("2026-12-07T15:15:00Z"), at("2026-12-07T16:15:00Z"))]);
    let brief = SignedDuration::from_mins(25);
    let short: Vec<Timestamp> = free_slots(&[], date(2026, 12, 7), 9..17, brief, &TimeZone::UTC, 3, None)
        .iter()
        .map(|slot| slot.start)
        .collect();
    assert_eq!(
        short,
        ["2026-12-07T09:00:00Z", "2026-12-07T09:30:00Z", "2026-12-07T10:00:00Z"].map(at),
        "a slot after one that ends off the quarter starts on the next"
    );
    let night = free_slots(&[], date(2026, 12, 7), 23..24, hour, &TimeZone::UTC, 4, None);
    assert_eq!(night, [Window::new(at("2026-12-07T23:00:00Z"), at("2026-12-08T00:00:00Z"))], "24 is midnight");
}

#[test]
fn busy_times_join_what_takes_time_within_the_window() {
    let free = Event { availability: Availability::Free, ..timed("2026-12-07T08:00:00Z", "2026-12-07T18:00:00Z") };
    let occurrences: Vec<Occurrence> = vec![
        occurrence(timed("2026-12-07T10:30:00Z", "2026-12-07T11:30:00Z")),
        occurrence(timed("2026-12-07T06:00:00Z", "2026-12-07T09:30:00Z")),
        occurrence(timed("2026-12-07T11:00:00Z", "2026-12-07T12:00:00Z")),
        occurrence(timed("2026-12-07T12:00:00Z", "2026-12-07T12:30:00Z")),
        occurrence(timed("2026-12-07T20:00:00Z", "2026-12-07T21:00:00Z")),
        occurrence(timed("2026-12-07T15:00:00Z", "2026-12-07T15:00:00Z")),
        occurrence(free),
    ];
    let day = Window::new(at("2026-12-07T09:00:00Z"), at("2026-12-07T17:00:00Z"));
    assert_eq!(
        busy_times(&occurrences, day, &TimeZone::UTC),
        vec![
            Window::new(at("2026-12-07T09:00:00Z"), at("2026-12-07T09:30:00Z")),
            Window::new(at("2026-12-07T10:30:00Z"), at("2026-12-07T12:30:00Z")),
        ],
        "cut to the window, touching times joined, moments, free and outside ones left out"
    );
    let trip = Event::new(CalendarId(1), "trip", EventTime::day(date(2026, 12, 7)));
    let bangkok = TimeZone::get("Asia/Bangkok").unwrap();
    let whole = Window::new(at("2026-12-06T12:00:00Z"), at("2026-12-07T12:00:00Z"));
    assert_eq!(
        busy_times(&[occurrence(trip)], whole, &bangkok),
        vec![Window::new(at("2026-12-06T17:00:00Z"), at("2026-12-07T12:00:00Z"))],
        "an all-day event's day in the zone given"
    );
}
