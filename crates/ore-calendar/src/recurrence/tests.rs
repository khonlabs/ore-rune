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
fn a_series_whose_rule_ends_before_it_starts_never_happens() {
    let ended = recurrence(&["RRULE:FREQ=WEEKLY;UNTIL=20261206T165959Z"]);
    let first = InstanceStart::At(at("2026-12-07T02:00:00Z"));
    let window = Window::new(at("2026-12-01T00:00:00Z"), at("2027-02-01T00:00:00Z"));
    assert_eq!(ended.starts(first, &zone("Asia/Bangkok"), hour(), window), []);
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
fn the_last_start_is_the_last_instances_or_none_for_ever() {
    let bangkok = zone("Asia/Bangkok");
    let first = InstanceStart::At(at("2026-12-07T02:00:00Z"));
    let last = |lines: &[&str]| recurrence(lines).last_start(first, &bangkok);
    let monthly = ["RRULE:FREQ=MONTHLY;UNTIL=20270131T165959Z"];
    assert_eq!(last(&["RRULE:FREQ=WEEKLY;COUNT=3", "RDATE:20261210T020000Z"]), Some(at("2026-12-21T02:00:00Z")));
    assert_eq!(last(&monthly), Some(at("2027-01-07T02:00:00Z")), "not the last day it might have been");
    assert_eq!(last(&["RRULE:FREQ=DAILY;COUNT=2", "RDATE:20270301T020000Z"]), Some(at("2027-03-01T02:00:00Z")));
    assert_eq!(last(&["RRULE:FREQ=DAILY;COUNT=3", "EXDATE:20261209T020000Z"]), Some(at("2026-12-08T02:00:00Z")));
    assert_eq!(last(&["RRULE:FREQ=DAILY;COUNT=2", "EXRULE:FREQ=DAILY"]), Some(at("2026-12-07T02:00:00Z")));
    assert_eq!(last(&["RRULE:FREQ=MONTHLY"]), None);
    let days = recurrence(&["RRULE:FREQ=DAILY;COUNT=2"]);
    let all_day = days.last_start(InstanceStart::Day(date(2026, 12, 7)), &bangkok);
    assert_eq!(all_day, Some(start_of(date(2026, 12, 8), &bangkok)));
}

/// Where a series of `lines` starting at `first` in `zone` has its instances up to `last`.
fn all(lines: &Recurrence, first: InstanceStart, zone: &TimeZone, last: Date) -> Vec<InstanceStart> {
    let window = days(date(2026, 1, 1), last, zone);
    let starts = lines.starts(first, zone, SignedDuration::ZERO, window).into_iter();
    starts.filter(|start| start.first_moment(zone) < window.end).collect()
}

#[test]
fn a_series_first_instance_is_where_it_starts_even_the_second_time_the_clocks_show_it() {
    let new_york = zone("America/New_York");
    // 01:30 on 1 November 2026 comes twice; this one starts the second time.
    let second = InstanceStart::At(at("2026-11-01T06:30:00Z"));
    let daily = recurrence(&["RRULE:FREQ=DAILY;COUNT=2"]);
    let starts = all(&daily, second, &new_york, date(2026, 11, 30));
    assert_eq!(starts, [second, InstanceStart::At(at("2026-11-02T06:30:00Z"))]);
}

#[test]
fn a_rule_ends_at_the_moment_it_says_on_the_days_the_clocks_change() {
    let new_york = zone("America/New_York");
    // Daily at 02:30, which 8 March 2026 skips: that day's is at 03:30, 07:30 in UTC.
    let first = InstanceStart::At(at("2026-03-06T07:30:00Z"));
    let until = |moment: &str| {
        let daily = recurrence(&[&format!("RRULE:FREQ=DAILY;UNTIL={moment}")]);
        all(&daily, first, &new_york, date(2026, 3, 31)).len()
    };
    assert_eq!(until("20260308T070000Z"), 2, "03:00 comes before it");
    assert_eq!(until("20260308T073000Z"), 3);
}

#[test]
fn an_all_day_series_reads_a_midnight_in_utc_as_that_day_wherever_it_is() {
    let first = InstanceStart::Day(date(2026, 12, 7));
    let daily = recurrence(&["RRULE:FREQ=DAILY;UNTIL=20261210T000000Z", "EXDATE:20261208T000000Z"]);
    let days = [7, 9, 10].map(|day| InstanceStart::Day(date(2026, 12, day)));
    for name in ["America/New_York", "Asia/Bangkok", "UTC"] {
        assert_eq!(all(&daily, first, &zone(name), date(2026, 12, 31)), days, "{name}");
    }
    let midnight_in_bangkok = recurrence(&["RRULE:FREQ=DAILY;UNTIL=20261207T170000Z"]);
    assert_eq!(all(&midnight_in_bangkok, first, &zone("Asia/Bangkok"), date(2026, 12, 31)).len(), 2, "the 8th");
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
    let following = following.unwrap();
    assert_eq!(ending.lines, ["RRULE:FREQ=DAILY;COUNT=3", "EXDATE:20261209T090000Z", "RDATE:20261205T090000Z"]);
    assert_eq!(following.lines, ["RRULE:FREQ=DAILY;COUNT=7", "EXDATE:20261209T090000Z", "RDATE:20261230T090000Z"]);
}

#[test]
fn a_series_without_a_count_ends_the_day_before_the_split_and_goes_on_as_it_was() {
    let weekly = recurrence(&["RRULE:FREQ=WEEKLY;BYDAY=MO,WE"]);
    let first = InstanceStart::Day(date(2026, 12, 7));
    let (ending, following) = weekly.split(InstanceStart::Day(date(2026, 12, 16)), first, &TimeZone::UTC).unwrap();
    let following = following.unwrap();
    assert_eq!(ending.lines, ["RRULE:FREQ=WEEKLY;UNTIL=20261215;BYDAY=MO,WE"]);
    assert_eq!(following.lines, ["RRULE:FREQ=WEEKLY;BYDAY=MO,WE"]);

    let timed = recurrence(&["RRULE:FREQ=DAILY"]);
    let start = InstanceStart::At(at("2026-12-07T02:00:00Z"));
    let bangkok = zone("Asia/Bangkok");
    let (ending, _) = timed.split(InstanceStart::At(at("2026-12-09T02:00:00Z")), start, &bangkok).unwrap();
    assert_eq!(ending.lines, ["RRULE:FREQ=DAILY;UNTIL=20261208T165959Z"], "the last second of the 8th in Bangkok");
}

#[test]
fn a_series_split_around_the_day_the_clocks_skip_its_time_has_each_instance_in_one_part() {
    let new_york = zone("America/New_York");
    // Daily at 02:30, which 8 March 2026 skips: that day's is at 03:30.
    let first = InstanceStart::At(at("2026-03-06T07:30:00Z"));
    let skipped = InstanceStart::At(at("2026-03-08T07:30:00Z"));
    let day_after = InstanceStart::At(at("2026-03-09T06:30:00Z"));
    for rule in ["RRULE:FREQ=DAILY;COUNT=5", "RRULE:FREQ=DAILY;UNTIL=20260310T063000Z"] {
        let daily = recurrence(&[rule]);
        let last = date(2026, 3, 31);
        let (ending, following) = daily.split(day_after, first, &new_york).unwrap();
        assert_eq!(all(&ending, first, &new_york, last).len(), 3, "{rule}: {ending:?}");
        assert_eq!(all(&following.unwrap(), day_after, &new_york, last).len(), 2, "{rule}");
        let (ending, following) = daily.split(skipped, first, &new_york).unwrap();
        assert_eq!(all(&ending, first, &new_york, last).len(), 2, "{rule}: {ending:?}");
        assert_eq!(following, None, "started at 03:30 it would stay there");
    }
}

#[test]
fn a_series_carries_on_only_from_a_day_its_rules_go_on_from() {
    let monday = InstanceStart::Day(date(2026, 12, 7));
    let thursday = InstanceStart::Day(date(2026, 12, 10));
    let utc = TimeZone::UTC;
    // A Thursday added to a series of Mondays: from there, "weekly" would be Thursdays.
    let mondays = recurrence(&["RRULE:FREQ=WEEKLY", "RDATE;VALUE=DATE:20261210"]);
    let (ending, following) = mondays.split(thursday, monday, &utc).unwrap();
    assert_eq!((ending.lines[0].as_str(), following), ("RRULE:FREQ=WEEKLY;UNTIL=20261209", None));
    // Its rule over by then, the days added go on alone.
    let ended = recurrence(&["RRULE:FREQ=WEEKLY;COUNT=1", "RDATE;VALUE=DATE:20261210,20261224"]);
    let (_, following) = ended.split(thursday, monday, &utc).unwrap();
    assert_eq!(following.unwrap().lines, ["RDATE;VALUE=DATE:20261210,20261224"]);
    // Every third day left out, counted from the first.
    let counted = recurrence(&["RRULE:FREQ=DAILY", "EXRULE:FREQ=DAILY;INTERVAL=3"]);
    assert_eq!(counted.split(InstanceStart::Day(date(2026, 12, 9)), monday, &utc).unwrap().1, None);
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
fn a_new_rule_keeps_the_dates() {
    let series = recurrence(&["RRULE:FREQ=WEEKLY;BYDAY=MO", "EXDATE;VALUE=DATE:20261214"]);
    let monthly = "FREQ=MONTHLY".parse().unwrap();
    assert_eq!(series.replacing_rule(&monthly).lines, ["RRULE:FREQ=MONTHLY", "EXDATE;VALUE=DATE:20261214"]);
}
