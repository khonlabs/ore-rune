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
fn an_event_within_a_day_shows_its_times_and_one_across_days_its_days_too() {
    let within = EventTime::timed(at("2026-12-09T09:00:00Z"), at("2026-12-09T10:30:00Z"), None);
    assert_eq!(range(&within, &TimeZone::UTC), "09:00 – 10:30");
    assert_eq!(range(&within, &bangkok()), "16:00 – 17:30");

    let across = EventTime::timed(at("2026-12-11T23:00:00Z"), at("2026-12-12T01:00:00Z"), None);
    assert_eq!(range(&across, &TimeZone::UTC), "Fri 11 Dec 23:00 – Sat 12 Dec 01:00");
    assert_eq!(range(&across, &bangkok()), "06:00 – 08:00", "within one day in Bangkok");
}

#[test]
fn an_all_day_event_says_so_or_names_its_days() {
    let one = EventTime::AllDay { start: date(2026, 12, 9), end: date(2026, 12, 10) };
    assert_eq!(range(&one, &TimeZone::UTC), "All day");
    let three = EventTime::AllDay { start: date(2026, 12, 9), end: date(2026, 12, 12) };
    assert_eq!(range(&three, &bangkok()), "9 – 11 Dec", "whole days are the same days anywhere");
}

#[test]
fn a_run_of_days_names_its_month_and_year_once_unless_it_crosses_them() {
    assert_eq!(days(date(2026, 12, 9), date(2026, 12, 11)), "9 – 11 Dec");
    assert_eq!(days(date(2026, 11, 30), date(2026, 12, 2)), "30 Nov – 2 Dec");
    assert_eq!(days(date(2026, 12, 30), date(2027, 1, 2)), "30 Dec 2026 – 2 Jan 2027");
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

    let within = EventTime::timed(at("2026-12-09T09:00:00Z"), at("2026-12-09T10:30:00Z"), None);
    assert_eq!(on_day(&within, date(2026, 12, 9), utc), "09:00 – 10:30");
    let days = EventTime::AllDay { start: date(2026, 12, 10), end: date(2026, 12, 12) };
    assert_eq!(on_day(&days, date(2026, 12, 11), utc), "All day");
}
