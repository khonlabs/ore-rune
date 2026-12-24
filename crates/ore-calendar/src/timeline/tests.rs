use std::sync::Arc;

use jiff::Timestamp;
use jiff::civil::{Date, date};
use jiff::tz::TimeZone;

use super::{Repeating, Timeline};
use crate::calendar::CalendarId;
use crate::event::{Event, Series, Status};
use crate::recurrence::Recurrence;
use crate::time::{EventTime, InstanceStart, Window};

const WORK: CalendarId = CalendarId(1);
const HOME: CalendarId = CalendarId(2);

fn at(text: &str) -> Timestamp {
    text.parse().unwrap()
}

fn event(calendar: CalendarId, title: &str, time: EventTime) -> Arc<Event> {
    Arc::new(Event { title: title.to_owned(), ..Event::new(calendar, title, time) })
}

fn from_to(start: &str, end: &str) -> EventTime {
    EventTime::timed(at(start), at(end), Some("UTC"))
}

fn timeline(events: &[Arc<Event>]) -> Timeline {
    Timeline::of(events, |_| TimeZone::UTC)
}

/// The titles of what happens on `day`, read in `zone`.
fn titles(timeline: &Timeline, day: Date, zone: &TimeZone) -> Vec<String> {
    let found = timeline.occurrences(Window::days(day, day, zone), zone, |calendar| calendar == WORK);
    found.into_iter().map(|occurrence| occurrence.event.title.clone()).collect()
}

#[test]
fn a_day_finds_what_is_still_on_however_long_ago_it_started() {
    let events = [
        event(WORK, "Term", EventTime::AllDay { start: date(2026, 8, 10), end: date(2026, 12, 19) }),
        event(WORK, "Trip", EventTime::AllDay { start: date(2026, 12, 1), end: date(2026, 12, 8) }),
        event(WORK, "Release", from_to("2026-12-06T22:00:00Z", "2026-12-07T02:00:00Z")),
        event(WORK, "Day before", from_to("2026-12-06T22:00:00Z", "2026-12-07T00:00:00Z")),
        event(WORK, "Day after", from_to("2026-12-08T00:00:00Z", "2026-12-08T01:00:00Z")),
        event(HOME, "Elsewhere", from_to("2026-12-07T09:00:00Z", "2026-12-07T10:00:00Z")),
    ];
    let mut timeline = timeline(&events);
    assert_eq!(titles(&timeline, date(2026, 12, 7), &TimeZone::UTC), ["Term", "Trip", "Release"]);
    assert_eq!(titles(&timeline, date(2026, 12, 8), &TimeZone::UTC), ["Term", "Day after"]);
    for event in &events[..3] {
        timeline.remove(std::slice::from_ref(event));
    }
    assert!(titles(&timeline, date(2026, 12, 7), &TimeZone::UTC).is_empty(), "taken out, however long");
}

#[test]
fn whole_days_are_found_wherever_the_person_is() {
    let timeline = timeline(&[event(WORK, "Holiday", EventTime::day(date(2026, 12, 7)))]);
    for zone in ["Pacific/Kiritimati", "Asia/Bangkok", "Etc/GMT+12"].map(|name| TimeZone::get(name).unwrap()) {
        assert_eq!(titles(&timeline, date(2026, 12, 7), &zone), ["Holiday"]);
        assert!(titles(&timeline, date(2026, 12, 6), &zone).is_empty());
        assert!(titles(&timeline, date(2026, 12, 8), &zone).is_empty());
    }
}

/// A series of ten Mondays from 7 December 2026, those of `changed` with a row of their own.
fn weekly(changed: &[&str]) -> Arc<Repeating> {
    let series = Series::Recurring(Recurrence { lines: vec!["RRULE:FREQ=WEEKLY;COUNT=10".to_owned()] });
    let time = from_to("2026-12-07T09:00:00Z", "2026-12-07T10:00:00Z");
    let series = Event { series, ..Event::new(WORK, "w", time) };
    let row = |start: &&str| Event {
        status: Status::Cancelled,
        ..series.instance_row(InstanceStart::At(at(start)), &TimeZone::UTC)
    };
    let mut family: Vec<Arc<Event>> = changed.iter().map(row).map(Arc::new).collect();
    family.push(Arc::new(series));
    Arc::clone(timeline(&family).series().next().unwrap())
}

#[test]
fn a_series_first_or_last_occurrence_in_a_stretch_is_found_whatever_the_stretch() {
    let window = Window::days(date(2026, 12, 10), date(2027, 1, 31), &TimeZone::UTC);
    let start = |text: &str| Some(InstanceStart::At(at(text)));
    let first = |series: &Repeating, window| series.first_in(window, &TimeZone::UTC).and_then(|first| first.instance);
    let last = |series: &Repeating, window| series.last_in(window, &TimeZone::UTC).and_then(|last| last.instance);
    let plain = weekly(&[]);
    assert_eq!(first(&plain, window), start("2026-12-14T09:00:00Z"));
    assert_eq!(last(&plain, window), start("2027-01-25T09:00:00Z"));
    let ever = Window::new(Timestamp::MIN, Timestamp::MAX);
    assert_eq!(first(&plain, ever), start("2026-12-07T09:00:00Z"));
    assert_eq!(last(&plain, ever), start("2027-02-08T09:00:00Z"));
    let before = Window::days(date(2026, 11, 1), date(2026, 11, 30), &TimeZone::UTC);
    assert_eq!((first(&plain, before), last(&plain, before)), (None, None));

    // An instance moved or cancelled on its own: its own row stands for it.
    let changed = weekly(&["2026-12-14T09:00:00Z", "2027-01-25T09:00:00Z"]);
    assert_eq!(first(&changed, window), start("2026-12-21T09:00:00Z"));
    assert_eq!(last(&changed, window), start("2027-01-18T09:00:00Z"));
}
