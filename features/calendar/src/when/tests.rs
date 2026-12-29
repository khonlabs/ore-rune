use jiff::civil::date;
use ore_calendar::calendar::CalendarId;
use ore_calendar::time::{InstanceStart, zone_named};

use super::*;
use crate::tests::at;

fn bangkok() -> TimeZone {
    zone_named("Asia/Bangkok").unwrap()
}

#[test]
fn times_are_on_the_24_hour_clock_in_the_zone_read() {
    assert_eq!(time(at("2026-12-09T02:41:00Z"), &TimeZone::UTC), "02:41");
    assert_eq!(time(at("2026-12-09T14:41:00Z"), &bangkok()), "21:41");
    assert_eq!(hour(9), "09:00");
    assert_eq!(hour(23), "23:00");
}

#[test]
fn weekdays_are_written_whole_short_and_as_an_initial() {
    let day = date(2026, 12, 9);
    assert_eq!(weekday_and_date(day), "Wed 9 Dec");
    assert_eq!(short_weekday(day), "Wed");
    assert_eq!(narrow_weekday(day), "W");
    assert_eq!(narrow_weekday(date(2026, 12, 12)), "S");
}

#[test]
fn an_event_key_names_its_calendar_its_id_and_its_instance() {
    let mut id = EventId { calendar: CalendarId(3), event: "standup".to_owned(), instance: None };
    assert_eq!(event_key(&id), "event-3-standup");
    id.instance = Some(InstanceStart::Day(date(2026, 12, 9)));
    assert_eq!(event_key(&id), "event-3-standup-20261209");
    id.instance = Some(InstanceStart::At(at("2026-12-09T09:00:00Z")));
    assert_eq!(event_key(&id), "event-3-standup-20261209T090000Z");
}

#[test]
fn a_list_says_how_an_event_across_days_stands_on_each_of_them() {
    let across = EventTime::timed(at("2026-12-11T22:00:00Z"), at("2026-12-13T01:00:00Z"), None);
    let utc = &TimeZone::UTC;
    assert_eq!(on_day(&across, date(2026, 12, 11), utc), "From 22:00");
    assert_eq!(on_day(&across, date(2026, 12, 12), utc), "All day");
    assert_eq!(on_day(&across, date(2026, 12, 13), utc), "Until 01:00");

    let to_midnight = EventTime::timed(at("2026-12-11T22:00:00Z"), at("2026-12-13T00:00:00Z"), None);
    assert_eq!(on_day(&to_midnight, date(2026, 12, 12), utc), "All day", "its last day is a whole one");
    let whole = EventTime::timed(at("2026-12-09T00:00:00Z"), at("2026-12-10T00:00:00Z"), None);
    assert_eq!(on_day(&whole, date(2026, 12, 9), utc), "All day");
    let evening = EventTime::timed(at("2026-12-09T20:00:00Z"), at("2026-12-10T00:00:00Z"), None);
    assert_eq!(on_day(&evening, date(2026, 12, 9), utc), "20:00 – 00:00");

    let within = EventTime::timed(at("2026-12-09T09:00:00Z"), at("2026-12-09T10:30:00Z"), None);
    assert_eq!(on_day(&within, date(2026, 12, 9), utc), "09:00 – 10:30");
    let days = EventTime::AllDay { start: date(2026, 12, 10), end: date(2026, 12, 12) };
    assert_eq!(on_day(&days, date(2026, 12, 11), utc), "All day");
}

#[test]
fn an_event_over_whole_days_says_which_of_them_a_day_is() {
    let utc = &TimeZone::UTC;
    let exams = EventTime::AllDay { start: date(2026, 12, 30), end: date(2027, 1, 3) };
    assert_eq!(which_day(&exams, date(2026, 12, 30), utc).as_deref(), Some("Day 1 of 4"));
    assert_eq!(which_day(&exams, date(2027, 1, 2), utc).as_deref(), Some("Day 4 of 4"));
    let trip = EventTime::timed(at("2026-12-11T22:00:00Z"), at("2026-12-13T01:00:00Z"), None);
    assert_eq!(which_day(&trip, date(2026, 12, 12), utc).as_deref(), Some("Day 2 of 3"));

    let holiday = EventTime::AllDay { start: date(2026, 12, 10), end: date(2026, 12, 11) };
    assert_eq!(which_day(&holiday, date(2026, 12, 10), utc), None);
    let late = EventTime::timed(at("2026-12-11T23:00:00Z"), at("2026-12-12T01:00:00Z"), None);
    assert_eq!(which_day(&late, date(2026, 12, 12), utc), None, "\"Until 01:00\" says as much");
}

#[test]
fn a_screen_reader_hears_the_day_of_an_event_wherever_it_is_drawn() {
    let utc = &TimeZone::UTC;
    let standup = EventTime::timed(at("2026-12-08T09:00:00Z"), at("2026-12-08T09:15:00Z"), None);
    assert_eq!(spoken(&standup, utc), "Tue 8 Dec, 09:00 – 09:15");
    let holiday = EventTime::AllDay { start: date(2026, 12, 10), end: date(2026, 12, 11) };
    assert_eq!(spoken(&holiday, utc), "Thu 10 Dec, All day");
    let offsite = EventTime::AllDay { start: date(2026, 12, 10), end: date(2026, 12, 12) };
    assert_eq!(spoken(&offsite, utc), range(&offsite, utc), "its days say it already");
    assert_eq!(spoken_day(date(2026, 12, 9), true), "Wed 9 Dec, today");
    assert_eq!(spoken_day(date(2026, 12, 8), false), "Tue 8 Dec");
}
