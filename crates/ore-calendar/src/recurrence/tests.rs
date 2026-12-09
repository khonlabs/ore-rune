use jiff::civil::{Date, date};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};

use super::Recurrence;
use crate::time::{InstanceStart, Window, start_of};

fn zone(name: &str) -> TimeZone {
    TimeZone::get(name).unwrap()
}

fn at(text: &str) -> Timestamp {
    text.parse().unwrap()
}

fn recurrence(lines: &[&str]) -> Recurrence {
    Recurrence { lines: lines.iter().map(|line| (*line).to_owned()).collect() }
}

fn hour() -> SignedDuration {
    SignedDuration::from_hours(1)
}

/// The days from `first` through `last` in `zone`.
fn days(first: Date, last: Date, zone: &TimeZone) -> Window {
    Window::days(first, last, zone)
}

fn moments(starts: &[InstanceStart]) -> Vec<Timestamp> {
    starts
        .iter()
        .map(|start| match start {
            InstanceStart::At(at) => *at,
            InstanceStart::Day(day) => start_of(*day, &TimeZone::UTC),
        })
        .collect()
}

#[test]
fn a_weekly_series_keeps_its_time_of_day_on_its_own_clock_across_daylight_saving() {
    let new_york = zone("America/New_York");
    let weekly = recurrence(&["RRULE:FREQ=WEEKLY;BYDAY=MO"]);
    let first = InstanceStart::At(at("2026-10-19T13:00:00Z"));
    let window = days(date(2026, 10, 26), date(2026, 11, 5), &new_york);
    let starts = weekly.starts(first, &new_york, hour(), window);
    // The clocks go back on 1 November: 09:00 is 13:00 in UTC before and 14:00 after.
    assert_eq!(moments(&starts), vec![at("2026-10-26T13:00:00Z"), at("2026-11-02T14:00:00Z")]);
}

#[test]
fn excluded_dates_go_and_added_ones_come_whichever_way_they_are_written() {
    let bangkok = zone("Asia/Bangkok");
    let daily = recurrence(&[
        "RRULE:FREQ=DAILY;COUNT=6",
        "EXDATE;TZID=Asia/Bangkok:20261208T090000",
        "EXDATE:20261209T020000Z",
        "EXDATE;VALUE=DATE:20261210",
        "RDATE;VALUE=DATE:20261215",
        "RDATE:20261220T030000Z",
    ]);
    let first = InstanceStart::At(at("2026-12-07T02:00:00Z"));
    let window = days(date(2026, 12, 1), date(2026, 12, 31), &bangkok);
    let starts = daily.starts(first, &bangkok, hour(), window);
    let expected = [
        "2026-12-07T02:00:00Z",
        "2026-12-11T02:00:00Z",
        "2026-12-12T02:00:00Z",
        // A date alone names that day's instance, at the series' time.
        "2026-12-15T02:00:00Z",
        "2026-12-20T03:00:00Z",
    ];
    assert_eq!(moments(&starts), expected.map(at));
}

#[test]
fn a_series_with_no_rule_it_can_read_shows_its_first_instance_alone_and_keeps_the_line() {
    let hourly = recurrence(&["RRULE:FREQ=HOURLY;INTERVAL=2", "X-SOMETHING:else"]);
    let first = InstanceStart::At(at("2026-12-07T02:00:00Z"));
    let window = days(date(2026, 12, 7), date(2026, 12, 7), &TimeZone::UTC);
    assert_eq!(hourly.starts(first, &TimeZone::UTC, hour(), window), vec![first]);
    let parsed = hourly.parsed(false, &TimeZone::UTC);
    assert_eq!(parsed.unreadable, hourly.lines);
    assert_eq!(parsed.editable_rule(), None);
    assert_eq!(hourly.last_start(first, &TimeZone::UTC), None);
}

#[test]
fn an_all_day_series_stops_on_its_last_day_and_exclusion_rules_take_dates_out() {
    let weekdays = recurrence(&[
        "RRULE:FREQ=DAILY;UNTIL=20261211",
        "EXRULE:FREQ=WEEKLY;BYDAY=WE",
        "RRULE:FREQ=WEEKLY;BYDAY=SU;COUNT=2",
    ]);
    let first = InstanceStart::Day(date(2026, 12, 6));
    let window = days(date(2026, 12, 1), date(2026, 12, 31), &TimeZone::UTC);
    let starts = weekdays.starts(first, &zone("Asia/Bangkok"), SignedDuration::from_hours(24), window);
    let days = [6, 7, 8, 10, 11, 13].map(|day| InstanceStart::Day(date(2026, 12, day)));
    assert_eq!(starts, days, "Sunday the 13th from the second rule; Wednesday the 9th taken out");
}

#[test]
fn an_instance_starting_before_the_window_but_running_into_it_is_found() {
    let weekly = recurrence(&["RRULE:FREQ=WEEKLY"]);
    let first = InstanceStart::At(at("2026-11-30T20:00:00Z"));
    let window = Window::new(at("2026-12-08T00:00:00Z"), at("2026-12-09T00:00:00Z"));
    let starts = weekly.starts(first, &TimeZone::UTC, SignedDuration::from_hours(30), window);
    assert!(starts.contains(&InstanceStart::At(at("2026-12-07T20:00:00Z"))));
}

#[test]
fn a_long_running_series_is_placed_from_where_the_window_is() {
    let daily = recurrence(&["RRULE:FREQ=DAILY"]);
    let first = InstanceStart::Day(date(1990, 1, 1));
    let window = days(date(2026, 12, 7), date(2026, 12, 7), &TimeZone::UTC);
    let starts = daily.starts(first, &TimeZone::UTC, SignedDuration::from_hours(24), window);
    assert!(starts.contains(&InstanceStart::Day(date(2026, 12, 7))));
    assert!(starts.len() <= 4, "the day and its slack: {starts:?}");
}

#[test]
fn the_last_start_is_where_the_count_or_last_day_ends_or_none_for_ever() {
    let bangkok = zone("Asia/Bangkok");
    let first = InstanceStart::At(at("2026-12-07T02:00:00Z"));
    let counted = recurrence(&["RRULE:FREQ=WEEKLY;COUNT=3", "RDATE:20261210T020000Z"]);
    assert_eq!(counted.last_start(first, &bangkok), Some(at("2026-12-21T02:00:00Z")));
    let until = recurrence(&["RRULE:FREQ=DAILY;UNTIL=20270131T020000Z"]);
    assert_eq!(until.last_start(first, &bangkok), Some(at("2027-01-31T02:00:00Z")));
    let added = recurrence(&["RRULE:FREQ=DAILY;COUNT=2", "RDATE:20270301T020000Z"]);
    assert_eq!(added.last_start(first, &bangkok), Some(at("2027-03-01T02:00:00Z")));
    assert_eq!(recurrence(&["RRULE:FREQ=MONTHLY"]).last_start(first, &bangkok), None);
    let days = recurrence(&["RRULE:FREQ=DAILY;COUNT=2"]);
    let all_day = days.last_start(InstanceStart::Day(date(2026, 12, 7)), &bangkok);
    assert_eq!(all_day, Some(start_of(date(2026, 12, 9), &bangkok)), "the end of its last day");
}

#[test]
fn a_counted_series_splits_its_count_and_dates_go_with_the_part_they_fall_in() {
    let utc = TimeZone::UTC;
    let series = recurrence(&[
        "RRULE:FREQ=DAILY;COUNT=10",
        "EXDATE:20261209T090000Z",
        "RDATE:20261205T090000Z,20261230T090000Z",
    ]);
    let first = InstanceStart::At(at("2026-12-07T09:00:00Z"));
    let (ending, following) = series.split(InstanceStart::At(at("2026-12-10T09:00:00Z")), first, &utc).unwrap();
    assert_eq!(ending.lines, ["RRULE:FREQ=DAILY;COUNT=3", "EXDATE:20261209T090000Z", "RDATE:20261205T090000Z"]);
    assert_eq!(following.lines, ["RRULE:FREQ=DAILY;COUNT=7", "EXDATE:20261209T090000Z", "RDATE:20261230T090000Z"]);
}

#[test]
fn a_series_without_a_count_ends_before_the_split_and_goes_on_as_it_was() {
    let weekly = recurrence(&["RRULE:FREQ=WEEKLY;BYDAY=MO,WE"]);
    let first = InstanceStart::Day(date(2026, 12, 7));
    let (ending, following) = weekly.split(InstanceStart::Day(date(2026, 12, 16)), first, &TimeZone::UTC).unwrap();
    assert_eq!(ending.lines, ["RRULE:FREQ=WEEKLY;UNTIL=20261215;BYDAY=MO,WE"]);
    assert_eq!(following.lines, ["RRULE:FREQ=WEEKLY;BYDAY=MO,WE"]);

    let timed = recurrence(&["RRULE:FREQ=DAILY"]);
    let start = InstanceStart::At(at("2026-12-07T09:00:00Z"));
    let (ending, _) = timed.split(InstanceStart::At(at("2026-12-09T09:00:00Z")), start, &TimeZone::UTC).unwrap();
    assert_eq!(ending.lines, ["RRULE:FREQ=DAILY;UNTIL=20261209T085959Z"]);
}

#[test]
fn a_split_at_the_first_instance_or_past_the_end_is_none() {
    let first = InstanceStart::Day(date(2026, 12, 7));
    let counted = recurrence(&["RRULE:FREQ=DAILY;COUNT=3"]);
    assert_eq!(counted.split(first, first, &TimeZone::UTC), None);
    assert_eq!(counted.split(InstanceStart::Day(date(2026, 12, 20)), first, &TimeZone::UTC), None);
    let ended = recurrence(&["RRULE:FREQ=DAILY;UNTIL=20261209"]);
    assert_eq!(ended.split(InstanceStart::Day(date(2026, 12, 20)), first, &TimeZone::UTC), None);
}

#[test]
fn a_new_rule_keeps_the_dates_and_a_moved_weekly_series_moves_its_day() {
    let series = recurrence(&["RRULE:FREQ=WEEKLY;BYDAY=MO", "EXDATE;VALUE=DATE:20261214"]);
    let monthly = "FREQ=MONTHLY".parse().unwrap();
    assert_eq!(series.replacing_rule(&monthly).lines, ["RRULE:FREQ=MONTHLY", "EXDATE;VALUE=DATE:20261214"]);
    // Monday 7 December 2026 to the Tuesday after.
    let (monday, tuesday) = (date(2026, 12, 7), date(2026, 12, 8));
    let moved = series.moving_first_day(monday, tuesday);
    assert_eq!(moved.lines, ["RRULE:FREQ=WEEKLY;BYDAY=TU", "EXDATE;VALUE=DATE:20261214"]);
    let two_days = recurrence(&["RRULE:FREQ=WEEKLY;BYDAY=MO,TH"]);
    assert_eq!(two_days.moving_first_day(monday, tuesday), two_days, "two days stay");
    let first_monday = recurrence(&["RRULE:FREQ=MONTHLY;BYDAY=1MO;X-OWN=kept"]);
    assert_eq!(first_monday.moving_first_day(monday, tuesday).lines, ["RRULE:FREQ=MONTHLY;BYDAY=2TU"]);
    assert_eq!(first_monday.moving_first_day(monday, monday), first_monday, "a line not moved stays as written");
}
