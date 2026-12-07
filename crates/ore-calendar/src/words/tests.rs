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
