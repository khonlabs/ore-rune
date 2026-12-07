use std::sync::Arc;

use jiff::civil::date;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};

use super::{FreeBusy, WORKING_DAY_MINUTES, busy_minutes, busy_times, free_slots};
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
fn a_days_busy_time_counts_overlaps_once_and_a_whole_day_as_a_working_day() {
    let declined = Event {
        organizer: Some(Person { email: Some("ploy@example.com".to_owned()), ..Person::default() }),
        attendees: vec![Attendee { is_self: true, response: Response::Declined, ..Attendee::new("me@example.com") }],
        ..timed("2026-12-07T13:00:00Z", "2026-12-07T17:00:00Z")
    };
    let events = [
        timed("2026-12-07T09:00:00Z", "2026-12-07T11:00:00Z"),
        timed("2026-12-07T10:00:00Z", "2026-12-07T12:00:00Z"),
        Event { availability: Availability::Free, ..timed("2026-12-07T12:00:00Z", "2026-12-07T13:00:00Z") },
        declined,
        Event {
            kind: Kind::WorkingLocation(WorkPlace::Home),
            time: EventTime::day(date(2026, 12, 8)),
            ..timed("2026-12-08T00:00:00Z", "2026-12-08T00:00:00Z")
        },
        timed("2026-12-08T23:00:00Z", "2026-12-09T01:30:00Z"),
        Event { time: EventTime::day(date(2026, 12, 9)), ..timed("2026-12-09T00:00:00Z", "2026-12-09T00:00:00Z") },
        timed("2026-12-20T09:00:00Z", "2026-12-20T10:00:00Z"),
    ];
    let occurrences: Vec<Occurrence> = events.into_iter().map(occurrence).collect();
    let minutes = busy_minutes(&occurrences, date(2026, 12, 7), date(2026, 12, 10), &TimeZone::UTC);
    let days: Vec<(i8, u32)> = minutes.iter().map(|(day, minutes)| (day.day(), *minutes)).collect();
    assert_eq!(days, [(7, 180), (8, 60), (9, WORKING_DAY_MINUTES)], "the 20th is past the days asked for");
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
        occurrence(free),
    ];
    let day = Window::new(at("2026-12-07T09:00:00Z"), at("2026-12-07T17:00:00Z"));
    assert_eq!(
        busy_times(&occurrences, day, &TimeZone::UTC),
        vec![
            Window::new(at("2026-12-07T09:00:00Z"), at("2026-12-07T09:30:00Z")),
            Window::new(at("2026-12-07T10:30:00Z"), at("2026-12-07T12:30:00Z")),
        ],
        "cut to the window, touching times joined, free and outside ones left out"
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
