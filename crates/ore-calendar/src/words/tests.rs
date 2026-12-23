use jiff::Timestamp;
use jiff::civil::date;

use super::*;
use crate::time::zone_named;

fn at(text: &str) -> Timestamp {
    text.parse().unwrap()
}

fn bangkok() -> TimeZone {
    zone_named("Asia/Bangkok").unwrap()
}

#[test]
fn an_event_says_its_day_in_full_with_its_times_and_its_year_only_in_another() {
    let today = date(2026, 12, 6);
    let standup = EventTime::timed(at("2026-12-08T02:00:00Z"), at("2026-12-08T02:15:00Z"), None);
    assert_eq!(when(&standup, &bangkok(), today), "Tuesday 8 December · 09:00 – 09:15");

    let holiday = EventTime::AllDay { start: date(2027, 1, 8), end: date(2027, 1, 9) };
    assert_eq!(when(&holiday, &bangkok(), today), "Friday 8 January 2027");

    let trip = EventTime::AllDay { start: date(2026, 12, 9), end: date(2026, 12, 12) };
    assert_eq!(when(&trip, &bangkok(), today), "9 – 11 Dec", "days run as the views write them");
}

#[test]
fn an_event_across_days_in_another_year_says_its_year_too() {
    let today = date(2026, 12, 6);
    let conference = EventTime::AllDay { start: date(2027, 3, 3), end: date(2027, 3, 6) };
    assert_eq!(when(&conference, &bangkok(), today), "3 – 5 Mar 2027");
    let new_year = EventTime::AllDay { start: date(2026, 12, 31), end: date(2027, 1, 2) };
    assert_eq!(when(&new_year, &bangkok(), today), "31 Dec 2026 – 1 Jan 2027");

    let overnight = EventTime::timed(at("2027-03-03T22:00:00Z"), at("2027-03-04T01:00:00Z"), None);
    assert_eq!(when(&overnight, &TimeZone::UTC, today), "Wed 3 Mar 2027 22:00 – Thu 4 Mar 2027 01:00");
    let last_night = EventTime::timed(at("2026-12-31T22:00:00Z"), at("2027-01-01T01:00:00Z"), None);
    assert_eq!(when(&last_night, &TimeZone::UTC, today), "Thu 31 Dec 2026 22:00 – Fri 1 Jan 2027 01:00");
    let this_year = EventTime::timed(at("2026-12-11T23:00:00Z"), at("2026-12-12T01:00:00Z"), None);
    assert_eq!(when(&this_year, &TimeZone::UTC, today), "Fri 11 Dec 23:00 – Sat 12 Dec 01:00");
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
fn an_event_that_takes_no_time_says_its_moment_once() {
    let today = date(2026, 12, 6);
    let landing = EventTime::timed(at("2026-12-09T09:00:00Z"), at("2026-12-09T09:00:00Z"), None);
    assert_eq!(range(&landing, &TimeZone::UTC), "09:00");
    assert_eq!(when(&landing, &bangkok(), today), "Wednesday 9 December · 16:00");
}

#[test]
fn an_all_day_event_says_so_or_names_its_days() {
    let one = EventTime::AllDay { start: date(2026, 12, 9), end: date(2026, 12, 10) };
    assert_eq!(range(&one, &TimeZone::UTC), "All day");
    let three = EventTime::AllDay { start: date(2026, 12, 9), end: date(2026, 12, 12) };
    assert_eq!(range(&three, &bangkok()), "9 – 11 Dec", "whole days are the same days anywhere");
}

#[test]
fn an_event_from_midnight_to_midnight_is_whole_days_where_its_midnights_are() {
    let today = date(2026, 12, 6);
    let away = EventTime::timed(at("2026-12-08T17:00:00Z"), at("2026-12-09T17:00:00Z"), None);
    assert_eq!(range(&away, &bangkok()), "All day");
    assert_eq!(when(&away, &bangkok(), today), "Wednesday 9 December");
    assert_eq!(range(&away, &TimeZone::UTC), "Tue 8 Dec 17:00 – Wed 9 Dec 17:00");
    let longer = EventTime::timed(at("2026-12-08T17:00:00Z"), at("2026-12-11T17:00:00Z"), None);
    assert_eq!(when(&longer, &bangkok(), today), "9 – 11 Dec");
    // Clocks in Cairo go from midnight to 01:00 on 24 April 2026.
    let cairo = zone_named("Africa/Cairo").unwrap();
    let short = EventTime::timed(at("2026-04-23T22:00:00Z"), at("2026-04-24T21:00:00Z"), None);
    assert_eq!(range(&short, &cairo), "All day");
    let evening = EventTime::timed(at("2026-12-09T20:00:00Z"), at("2026-12-10T00:00:00Z"), None);
    assert_eq!(range(&evening, &TimeZone::UTC), "20:00 – 00:00");
}

#[test]
fn a_run_of_days_names_its_month_and_year_once_unless_it_crosses_them() {
    assert_eq!(days(date(2026, 12, 9), date(2026, 12, 11)), "9 – 11 Dec");
    assert_eq!(days(date(2026, 11, 30), date(2026, 12, 2)), "30 Nov – 2 Dec");
    assert_eq!(days(date(2026, 12, 30), date(2027, 1, 2)), "30 Dec 2026 – 2 Jan 2027");
}
