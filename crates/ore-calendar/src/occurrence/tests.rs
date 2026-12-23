use std::collections::HashMap;
use std::sync::Arc;

use jiff::Timestamp;
use jiff::civil::date;
use jiff::tz::TimeZone;

use super::{Occurrence, first_in, merging_copies, occurrences, within};
use crate::calendar::CalendarId;
use crate::event::{Attendee, Event, EventId, Person, Response, Series, Status};
use crate::recurrence::Recurrence;
use crate::time::{EventTime, InstanceStart, Window};

const WORK: CalendarId = CalendarId(1);
const HOME: CalendarId = CalendarId(2);

fn at(text: &str) -> Timestamp {
    text.parse().unwrap()
}

fn zone(name: &str) -> TimeZone {
    TimeZone::get(name).unwrap()
}

fn event(remote: &str, title: &str, time: EventTime) -> Event {
    Event { title: title.to_owned(), ..Event::new(WORK, remote, time) }
}

fn hour_at(start: &str, end: &str) -> EventTime {
    EventTime::timed(at(start), at(end), Some("UTC"))
}

fn titles(found: &[Occurrence]) -> Vec<&str> {
    found.iter().map(|occurrence| occurrence.event.title.as_str()).collect()
}

fn none(_: &Event) -> Option<TimeZone> {
    None
}

fn december_7th() -> Window {
    Window::days(date(2026, 12, 7), date(2026, 12, 7), &TimeZone::UTC)
}

#[test]
fn a_changed_instance_takes_the_place_of_the_one_its_series_would_make() {
    let mut standup = event("s", "Standup", hour_at("2026-12-07T09:00:00Z", "2026-12-07T09:15:00Z"));
    standup.series = Series::Recurring(Recurrence { lines: vec!["RRULE:FREQ=DAILY".to_owned()] });
    let tuesday = InstanceStart::At(at("2026-12-08T09:00:00Z"));
    let wednesday = InstanceStart::At(at("2026-12-09T09:00:00Z"));
    let mut moved = standup.instance_row(tuesday, &TimeZone::UTC);
    moved.time = hour_at("2026-12-08T11:00:00Z", "2026-12-08T11:15:00Z");
    moved.title = "Standup, later".to_owned();
    let mut cancelled = standup.instance_row(wednesday, &TimeZone::UTC);
    cancelled.status = Status::Cancelled;
    let events = [standup, moved, cancelled].map(Arc::new);

    let window = Window::days(date(2026, 12, 7), date(2026, 12, 10), &TimeZone::UTC);
    let found = occurrences(&events, window, &TimeZone::UTC, none);
    assert_eq!(titles(&found), ["Standup", "Standup, later", "Standup"]);
    assert_eq!(found[1].id(), EventId { calendar: WORK, event: "s".to_owned(), instance: Some(tuesday) });
    assert_eq!(found[1].id().instance, Some(tuesday), "the moved one is still Tuesday's");
    assert!(found[1].is(&found[1].id()), "an occurrence is the event its id names");
    assert!(!found[1].is(&found[0].id()), "and not another instance of its series");
    assert!(!found[1].is(&EventId { calendar: WORK, event: "s".to_owned(), instance: None }), "nor the series");
    assert_eq!(found[2].time.instance_start(), InstanceStart::At(at("2026-12-10T09:00:00Z")));
}

#[test]
fn a_day_shows_all_day_events_first_then_by_start_longer_before_shorter() {
    let events = [
        event("a", "Lunch", hour_at("2026-12-07T12:00:00Z", "2026-12-07T13:00:00Z")),
        event("b", "Review", hour_at("2026-12-07T09:00:00Z", "2026-12-07T09:30:00Z")),
        event("c", "Workshop", hour_at("2026-12-07T09:00:00Z", "2026-12-07T12:00:00Z")),
        event("d", "Holiday", EventTime::day(date(2026, 12, 7))),
        event("e", "Gone", hour_at("2026-12-07T10:00:00Z", "2026-12-07T11:00:00Z")),
        event("f", "Tomorrow", hour_at("2026-12-08T10:00:00Z", "2026-12-08T11:00:00Z")),
    ];
    let mut events = events.map(Arc::new);
    Arc::make_mut(&mut events[4]).status = Status::Cancelled;
    let found = occurrences(&events, december_7th(), &TimeZone::UTC, none);
    assert_eq!(titles(&found), ["Holiday", "Workshop", "Review", "Lunch"]);
}

#[test]
fn a_moment_with_no_length_happens_at_its_start() {
    let events = [
        event("a", "Deadline", hour_at("2026-12-07T00:00:00Z", "2026-12-07T00:00:00Z")),
        event("b", "Next day", hour_at("2026-12-08T00:00:00Z", "2026-12-08T00:00:00Z")),
        event("c", "Ends at midnight", hour_at("2026-12-06T23:00:00Z", "2026-12-07T00:00:00Z")),
    ]
    .map(Arc::new);
    assert_eq!(titles(&occurrences(&events, december_7th(), &TimeZone::UTC, none)), ["Deadline"]);
}

#[test]
fn whole_days_are_read_in_the_persons_zone() {
    let events = [Arc::new(event("a", "Holiday", EventTime::day(date(2026, 12, 7))))];
    let bangkok = zone("Asia/Bangkok");
    let bangkok_day = Window::days(date(2026, 12, 7), date(2026, 12, 7), &bangkok);
    assert_eq!(occurrences(&events, bangkok_day, &bangkok, none).len(), 1);
    let found = occurrences(&events, bangkok_day, &TimeZone::UTC, none);
    assert_eq!(found.len(), 1, "read in UTC the holiday starts at 07:00 in Bangkok, inside its day");
    let bangkok_day_before = Window::days(date(2026, 12, 6), date(2026, 12, 6), &bangkok);
    assert!(occurrences(&events, bangkok_day_before, &bangkok, none).is_empty());
}

#[test]
fn a_series_without_a_zone_counts_in_its_calendars() {
    let mut class = Event::new(
        WORK,
        "c",
        EventTime::Timed {
            start: at("2026-10-26T13:00:00Z"),
            end: at("2026-10-26T14:00:00Z"),
            zone: None,
            end_zone: None,
        },
    );
    class.series = Series::Recurring(Recurrence { lines: vec!["RRULE:FREQ=WEEKLY".to_owned()] });
    let events = [Arc::new(class)];
    let window = Window::days(date(2026, 11, 2), date(2026, 11, 2), &TimeZone::UTC);
    let new_york = |_: &Event| Some(zone("America/New_York"));
    let found = occurrences(&events, window, &TimeZone::UTC, new_york);
    assert_eq!(found[0].time.window(&TimeZone::UTC).start, at("2026-11-02T14:00:00Z"), "09:00 in New York");
    let found = occurrences(&events, window, &TimeZone::UTC, none);
    assert_eq!(found[0].time.window(&TimeZone::UTC).start, at("2026-11-02T13:00:00Z"), "else the person's zone");
}

#[test]
fn a_search_finds_a_series_first_or_last_occurrence_in_a_stretch() {
    let mut weekly = event("w", "Weekly", hour_at("2026-12-07T09:00:00Z", "2026-12-07T10:00:00Z"));
    weekly.series = Series::Recurring(Recurrence { lines: vec!["RRULE:FREQ=WEEKLY;COUNT=10".to_owned()] });
    let weekly = Arc::new(weekly);
    let window = Window::days(date(2026, 12, 10), date(2027, 1, 31), &TimeZone::UTC);
    let no_rows = |_: InstanceStart| false;
    let first = first_in(&weekly, window, false, &TimeZone::UTC, none, no_rows).unwrap();
    assert_eq!(first.instance, Some(InstanceStart::At(at("2026-12-14T09:00:00Z"))));
    let last = first_in(&weekly, window, true, &TimeZone::UTC, none, no_rows).unwrap();
    assert_eq!(last.instance, Some(InstanceStart::At(at("2027-01-25T09:00:00Z"))));
    let before = Window::days(date(2026, 11, 1), date(2026, 11, 30), &TimeZone::UTC);
    assert_eq!(first_in(&weekly, before, false, &TimeZone::UTC, none, no_rows), None);

    // The first instance moved or was cancelled on its own: its own row stands for it.
    let moved = |start: InstanceStart| start == InstanceStart::At(at("2026-12-14T09:00:00Z"));
    let first = first_in(&weekly, window, false, &TimeZone::UTC, none, moved).unwrap();
    assert_eq!(first.instance, Some(InstanceStart::At(at("2026-12-21T09:00:00Z"))));

    let page = occurrences(&[weekly], window, &TimeZone::UTC, none);
    let week = Window::days(date(2026, 12, 20), date(2026, 12, 26), &TimeZone::UTC);
    assert_eq!(within(&page, week, &TimeZone::UTC).len(), 1);
}

#[test]
fn one_invitation_on_two_calendars_shows_once_the_organizers_copy_or_the_first_calendars() {
    let time = hour_at("2026-12-07T09:00:00Z", "2026-12-07T10:00:00Z");
    let copy = |calendar: CalendarId, remote: &str, organizer: bool| {
        let mut event = Event::new(calendar, remote, time.clone());
        event.uid = Some("party@example.com".to_owned());
        event.organizer = Some(Person { email: Some("ploy@example.com".to_owned()), is_self: organizer, name: None });
        Occurrence::new(Arc::new(event), time.clone(), None)
    };
    let order = HashMap::from([(WORK, 0), (HOME, 1)]);
    let on = |occurrence: &Occurrence| -> Vec<CalendarId> { occurrence.copies().map(|copy| copy.calendar).collect() };
    let merged = merging_copies(vec![copy(WORK, "w", false), copy(HOME, "h", false)], &order);
    assert_eq!(merged.len(), 1);
    assert_eq!(on(&merged[0]), [WORK, HOME]);

    let merged = merging_copies(vec![copy(WORK, "w", false), copy(HOME, "h", true)], &order);
    assert_eq!(on(&merged[0]), [HOME, WORK], "the organizer's");

    let mut other = copy(HOME, "x", false);
    Arc::make_mut(&mut other.event).uid = None;
    assert_eq!(merging_copies(vec![copy(WORK, "w", false), other], &order).len(), 2, "no UID, no match");
}

#[test]
fn an_invitation_declined_from_one_calendar_and_accepted_from_another_shows_as_accepted() {
    let time = hour_at("2026-12-07T09:00:00Z", "2026-12-07T10:00:00Z");
    let copy = |calendar: CalendarId, response: Response| {
        let mut event = Event::new(calendar, "e", time.clone());
        event.uid = Some("party@example.com".to_owned());
        event.organizer = Some(Person { email: Some("ploy@example.com".to_owned()), is_self: false, name: None });
        event.attendees = vec![Attendee { is_self: true, response, ..Attendee::new("me@example.com") }];
        Occurrence::new(Arc::new(event), time.clone(), None)
    };
    let order = HashMap::from([(WORK, 0), (HOME, 1)]);
    let merged = merging_copies(vec![copy(WORK, Response::Declined), copy(HOME, Response::Accepted)], &order);
    assert_eq!((merged.len(), merged[0].event.calendar), (1, HOME), "the one the person is going by");
    let merged = merging_copies(vec![copy(WORK, Response::Declined), copy(HOME, Response::Declined)], &order);
    assert_eq!(merged[0].event.calendar, WORK, "declined from both: the first calendar's");
}
