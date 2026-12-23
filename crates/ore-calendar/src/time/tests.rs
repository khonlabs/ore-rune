use jiff::civil::{date, datetime};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};

use super::{EventTime, InstanceStart, Window, instant, start_of};

fn zone(name: &str) -> TimeZone {
    TimeZone::get(name).unwrap()
}

fn at(text: &str) -> Timestamp {
    text.parse().unwrap()
}

#[test]
fn a_day_starts_at_its_midnight_or_after_the_gap_when_the_clocks_skip_it() {
    assert_eq!(start_of(date(2026, 12, 7), &zone("Asia/Bangkok")), at("2026-12-06T17:00:00Z"));
    // Santiago moves its clocks from midnight to 01:00 in September.
    assert_eq!(start_of(date(2026, 9, 6), &zone("America/Santiago")), at("2026-09-06T04:00:00Z"));
    let gap = instant(datetime(2026, 3, 8, 2, 30, 0, 0), &zone("America/New_York"));
    assert_eq!(gap, at("2026-03-08T07:30:00Z"), "a skipped time reads after the gap");
    let twice = instant(datetime(2026, 11, 1, 1, 30, 0, 0), &zone("America/New_York"));
    assert_eq!(twice, at("2026-11-01T05:30:00Z"), "a time shown twice reads as the first");
}

#[test]
fn a_window_holds_its_start_and_not_its_end_and_a_moment_happens_at_its_start() {
    let window = Window::days(date(2026, 12, 7), date(2026, 12, 7), &TimeZone::UTC);
    assert_eq!(window.duration(), SignedDuration::from_hours(24));
    assert!(window.contains(at("2026-12-07T00:00:00Z")));
    assert!(!window.contains(at("2026-12-08T00:00:00Z")));
    assert!(window.touches(at("2026-12-07T09:00:00Z"), at("2026-12-07T09:00:00Z")));
    assert!(!window.touches(at("2026-12-08T00:00:00Z"), at("2026-12-08T00:00:00Z")));
    assert!(!window.touches(at("2026-12-06T23:00:00Z"), at("2026-12-07T00:00:00Z")), "ends as it begins");
}

#[test]
fn whole_days_cover_their_midnights_in_the_zone_they_are_read_in() {
    let holiday = EventTime::day(date(2026, 12, 10));
    let window = holiday.window(&zone("Asia/Bangkok"));
    assert_eq!((window.start, window.end), (at("2026-12-09T17:00:00Z"), at("2026-12-10T17:00:00Z")));
    assert_eq!(holiday.instance_start(), InstanceStart::Day(date(2026, 12, 10)));
}

#[test]
fn an_instance_keeps_the_series_length_and_its_time_of_day_on_the_series_clock() {
    let new_york = zone("America/New_York");
    let standup = EventTime::timed(at("2026-10-26T13:00:00Z"), at("2026-10-26T13:15:00Z"), Some("America/New_York"));
    // After the clocks go back on 1 November, 09:00 in New York is 14:00 in UTC.
    let after = standup.moved_to(InstanceStart::Day(date(2026, 11, 2)), &new_york);
    assert_eq!(
        after,
        EventTime::timed(at("2026-11-02T14:00:00Z"), at("2026-11-02T14:15:00Z"), Some("America/New_York"))
    );
    let given = standup.moved_to(InstanceStart::At(at("2026-11-03T14:00:00Z")), &new_york);
    assert_eq!(given.window(&new_york).start, at("2026-11-03T14:00:00Z"));

    let trip = EventTime::AllDay { start: date(2026, 12, 7), end: date(2026, 12, 10) };
    let later = trip.moved_to(InstanceStart::Day(date(2027, 1, 4)), &new_york);
    assert_eq!(later, EventTime::AllDay { start: date(2027, 1, 4), end: date(2027, 1, 7) });
}

#[test]
fn a_series_moves_as_its_moved_instance_did_on_its_own_clock() {
    let new_york = zone("America/New_York");
    let series = EventTime::timed(at("2026-10-26T13:00:00Z"), at("2026-10-26T14:00:00Z"), Some("America/New_York"));
    // The instance of 2 November (09:00, after the change) moved to 10:30 and made half an hour.
    let instance = series.moved_to(InstanceStart::Day(date(2026, 11, 2)), &new_york);
    let moved = EventTime::timed(at("2026-11-02T15:30:00Z"), at("2026-11-02T16:00:00Z"), Some("America/New_York"));
    let shifted = series.moved_by(&instance, &moved, &new_york);
    // 10:30 before the change too, which is 14:30 in UTC.
    assert_eq!(
        shifted,
        EventTime::timed(at("2026-10-26T14:30:00Z"), at("2026-10-26T15:00:00Z"), Some("America/New_York"))
    );

    let to_day = series.moved_by(&instance, &EventTime::day(date(2026, 11, 3)), &new_york);
    assert_eq!(to_day, EventTime::day(date(2026, 10, 27)), "a day later, made whole days");
    let days = EventTime::AllDay { start: date(2026, 10, 26), end: date(2026, 10, 28) };
    let first = days.moved_to(InstanceStart::Day(date(2026, 11, 2)), &new_york);
    let timed = days.moved_by(&first, &moved, &new_york);
    assert_eq!(
        timed,
        EventTime::timed(at("2026-10-26T14:30:00Z"), at("2026-10-26T15:00:00Z"), Some("America/New_York"))
    );
}

#[test]
fn instance_keys_read_back_and_starts_order_days_among_moments() {
    let day = InstanceStart::Day(date(2026, 10, 26));
    let moment = InstanceStart::At(at("2026-10-26T02:00:00Z"));
    assert_eq!(day.key(), "20261026");
    assert_eq!(moment.key(), "20261026T020000Z");
    assert_eq!(InstanceStart::from_key("20261026"), Some(day));
    assert_eq!(InstanceStart::from_key("20261026T020000Z"), Some(moment));
    assert_eq!(InstanceStart::from_key("20261026T020000"), None, "a key is in UTC");
    assert_eq!(InstanceStart::from_key("2026-10-26"), None);
    let midnight = InstanceStart::At(at("2026-10-26T00:00:00Z"));
    assert!(day < midnight && midnight < moment);
    assert!(InstanceStart::Day(date(2026, 10, 25)) < midnight);
}

#[test]
fn a_series_given_another_zone_is_at_the_time_given_on_that_zones_clock_all_year() {
    let (new_york, london) = (zone("America/New_York"), zone("Europe/London"));
    // Daily at 09:00 in New York from 1 March 2026; the instance of 20 March, once New York's clocks
    // have gone forward and London's haven't, made 14:00 in London, an hour later.
    let series = EventTime::timed(at("2026-03-01T14:00:00Z"), at("2026-03-01T15:00:00Z"), Some("America/New_York"));
    let instance = series.moved_to(InstanceStart::Day(date(2026, 3, 20)), &new_york);
    let moved = EventTime::timed(at("2026-03-20T14:00:00Z"), at("2026-03-20T15:00:00Z"), Some("Europe/London"));
    let first = series.moved_by(&instance, &moved, &new_york);
    assert_eq!(first, EventTime::timed(at("2026-03-01T14:00:00Z"), at("2026-03-01T15:00:00Z"), Some("Europe/London")));
    let summer = first.moved_to(InstanceStart::Day(date(2026, 7, 1)), &london);
    assert_eq!(summer.window(&london).start, at("2026-07-01T13:00:00Z"), "14:00 in London in July too");
}

#[test]
fn a_series_made_longer_from_the_instance_the_clocks_moved_keeps_its_time_of_day() {
    let new_york = zone("America/New_York");
    // Daily at 02:30, which 8 March 2026 skips: that day's instance is at 03:30.
    let series = EventTime::timed(at("2026-03-06T07:30:00Z"), at("2026-03-06T08:00:00Z"), Some("America/New_York"));
    let skipped = series.moved_to(InstanceStart::Day(date(2026, 3, 8)), &new_york);
    let longer = EventTime::timed(at("2026-03-08T07:30:00Z"), at("2026-03-08T08:30:00Z"), Some("America/New_York"));
    let first = EventTime::timed(at("2026-03-06T07:30:00Z"), at("2026-03-06T08:30:00Z"), Some("America/New_York"));
    assert_eq!(series.moved_by(&skipped, &longer, &new_york), first);
}
