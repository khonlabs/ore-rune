use jiff::civil::date;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};

use super::{drawn, drawn_days, into_hours, lengthened, moved, quarter_start, started};
use crate::time::EventTime;

fn zone(name: &str) -> TimeZone {
    TimeZone::get(name).unwrap()
}

fn at(text: &str) -> Timestamp {
    text.parse().unwrap()
}

fn timed(start: &str, end: &str) -> EventTime {
    EventTime::Timed { start: at(start), end: at(end), zone: Some("Asia/Tokyo".to_owned()), end_zone: None }
}

#[test]
fn an_event_moved_keeps_its_length_and_zones_and_its_time_of_day_on_another_day() {
    let bangkok = zone("Asia/Bangkok");
    let standup = timed("2026-12-07T02:00:00Z", "2026-12-07T02:30:00Z");
    assert_eq!(moved(&standup, 0, 45, &bangkok), timed("2026-12-07T02:45:00Z", "2026-12-07T03:15:00Z"));
    assert_eq!(moved(&standup, -2, -15, &bangkok), timed("2026-12-05T01:45:00Z", "2026-12-05T02:15:00Z"));
    let midnight = timed("2026-12-06T17:15:00Z", "2026-12-06T18:15:00Z");
    assert_eq!(
        moved(&midnight, 0, -30, &bangkok),
        timed("2026-12-06T16:45:00Z", "2026-12-06T17:45:00Z"),
        "00:15 half an hour back is 23:45 the day before"
    );

    let new_york = zone("America/New_York");
    let review = timed("2026-03-07T14:00:00Z", "2026-03-07T15:00:00Z");
    assert_eq!(
        moved(&review, 1, 0, &new_york),
        timed("2026-03-08T13:00:00Z", "2026-03-08T14:00:00Z"),
        "09:00 the day after, once the clocks went forward"
    );
    let early = timed("2026-03-08T06:30:00Z", "2026-03-08T07:00:00Z");
    assert_eq!(
        moved(&early, 0, 60, &new_york),
        timed("2026-03-08T07:30:00Z", "2026-03-08T08:00:00Z"),
        "01:30 an hour on the clock is 02:30, which is skipped: 03:30"
    );
}

#[test]
fn whole_days_move_by_days_alone() {
    let away = EventTime::AllDay { start: date(2026, 12, 7), end: date(2026, 12, 9) };
    let moved = moved(&away, 3, 45, &zone("Asia/Bangkok"));
    assert_eq!(moved, EventTime::AllDay { start: date(2026, 12, 10), end: date(2026, 12, 12) });
}

#[test]
fn a_move_a_day_one_way_and_minutes_the_other_makes_both() {
    let bangkok = zone("Asia/Bangkok");
    let standup = timed("2026-12-07T02:00:00Z", "2026-12-07T02:30:00Z");
    assert_eq!(
        moved(&standup, 1, -15, &bangkok),
        timed("2026-12-08T01:45:00Z", "2026-12-08T02:15:00Z"),
        "the next day, a quarter hour earlier: not the day before"
    );
    assert_eq!(moved(&standup, -1, 30, &bangkok), timed("2026-12-06T02:30:00Z", "2026-12-06T03:00:00Z"));
}

#[test]
fn a_move_across_an_hour_the_clocks_skip_or_show_twice_never_goes_the_other_way() {
    let new_york = zone("America/New_York");
    // 14 March 2027: at 02:00 the clocks go forward to 03:00.
    let three = timed("2027-03-14T07:00:00Z", "2027-03-14T07:30:00Z");
    let quarter_to_two = timed("2027-03-14T06:45:00Z", "2027-03-14T07:15:00Z");
    assert_eq!(moved(&three, 0, -15, &new_york), quarter_to_two, "01:45, before the gap: not 03:45");
    assert_eq!(moved(&quarter_to_two, 0, 15, &new_york), three, "02:00 is 03:00");
    let long = timed("2027-03-14T06:00:00Z", "2027-03-14T07:30:00Z");
    assert_eq!(
        lengthened(&long, -45, &new_york),
        timed("2027-03-14T06:00:00Z", "2027-03-14T06:45:00Z"),
        "from 03:30, 45 minutes shorter ends at 01:45: not longer, at 03:45"
    );

    // 7 November 2027: at 02:00 the clocks go back to 01:00, and show the hour from 01:00 twice.
    let second_one = timed("2027-11-07T06:00:00Z", "2027-11-07T06:30:00Z");
    assert_eq!(
        moved(&second_one, 0, 15, &new_york),
        timed("2027-11-07T06:15:00Z", "2027-11-07T06:45:00Z"),
        "01:15 the second time round: later, not 45 minutes earlier"
    );
    let first_quarter = timed("2027-11-07T05:15:00Z", "2027-11-07T05:45:00Z");
    assert_eq!(moved(&first_quarter, 0, -15, &new_york), timed("2027-11-07T05:00:00Z", "2027-11-07T05:30:00Z"));
}

#[test]
fn an_event_lengthened_ends_a_quarter_hour_after_its_start_at_least_and_by_the_end_of_its_day() {
    let bangkok = zone("Asia/Bangkok");
    let review = timed("2026-12-07T02:00:00Z", "2026-12-07T03:00:00Z");
    assert_eq!(lengthened(&review, 30, &bangkok), timed("2026-12-07T02:00:00Z", "2026-12-07T03:30:00Z"));
    assert_eq!(lengthened(&review, -120, &bangkok), timed("2026-12-07T02:00:00Z", "2026-12-07T02:15:00Z"));
    assert_eq!(
        lengthened(&review, 24 * 60, &bangkok),
        timed("2026-12-07T02:00:00Z", "2026-12-07T17:00:00Z"),
        "it stops at midnight, the bottom of the day dragged in"
    );
    let late = timed("2026-12-07T16:00:00Z", "2026-12-07T18:00:00Z");
    assert_eq!(
        lengthened(&late, 30, &bangkok),
        timed("2026-12-07T16:00:00Z", "2026-12-07T18:30:00Z"),
        "past midnight already, it ends within its last day"
    );
    let away = EventTime::AllDay { start: date(2026, 12, 7), end: date(2026, 12, 8) };
    assert_eq!(lengthened(&away, 60, &bangkok), away);
}

#[test]
fn a_time_drawn_across_a_day_holds_every_quarter_hour_touched_within_the_day() {
    let bangkok = zone("Asia/Bangkok");
    let day = date(2026, 12, 7);
    let span = |start: &str, end: &str| EventTime::timed(at(start), at(end), Some("Asia/Bangkok"));
    let nine_to_half_past_ten = span("2026-12-07T02:00:00Z", "2026-12-07T03:30:00Z");
    assert_eq!(drawn(day, 9 * 60 + 7, 10 * 60 + 20, &bangkok), nine_to_half_past_ten);
    assert_eq!(drawn(day, 10 * 60 + 20, 9 * 60 + 7, &bangkok), nine_to_half_past_ten, "drawn upward");
    assert_eq!(
        drawn(day, 9 * 60 + 7, 9 * 60 + 7, &bangkok),
        span("2026-12-07T02:00:00Z", "2026-12-07T02:15:00Z"),
        "a quarter hour at least"
    );
    assert_eq!(drawn(day, 23 * 60 + 50, 25 * 60, &bangkok), span("2026-12-07T16:45:00Z", "2026-12-07T17:00:00Z"));
    assert_eq!(drawn(day, -30, 20, &bangkok), span("2026-12-06T17:00:00Z", "2026-12-06T17:30:00Z"));

    let new_york = zone("America/New_York");
    let skipped = drawn(date(2026, 3, 8), 2 * 60, 3 * 60, &new_york);
    let EventTime::Timed { start, end, .. } = skipped else { panic!("{skipped:?}") };
    assert_eq!(start, at("2026-03-08T07:00:00Z"), "02:00 is skipped: 03:00");
    assert_eq!(end.duration_since(start), SignedDuration::from_mins(15), "still a quarter hour long");
}

#[test]
fn a_place_on_the_hours_starts_at_the_quarter_hour_it_falls_in() {
    let bangkok = zone("Asia/Bangkok");
    let day = date(2026, 12, 7);
    assert_eq!(quarter_start(day, 9 * 60 + 14, &bangkok), at("2026-12-07T02:00:00Z"));
    assert_eq!(quarter_start(day, 9 * 60 + 15, &bangkok), at("2026-12-07T02:15:00Z"));
    assert_eq!(quarter_start(day, -5, &bangkok), at("2026-12-06T17:00:00Z"), "before the day: its first");
    assert_eq!(quarter_start(day, 24 * 60, &bangkok), at("2026-12-07T16:45:00Z"), "past the day: its last");
}

#[test]
fn an_event_started_later_or_earlier_keeps_its_end_a_quarter_hour_at_least_and_within_its_first_day() {
    let bangkok = zone("Asia/Bangkok");
    // 09:00 to 10:00 in Bangkok.
    let review = timed("2026-12-07T02:00:00Z", "2026-12-07T03:00:00Z");
    assert_eq!(started(&review, 30, &bangkok), timed("2026-12-07T02:30:00Z", "2026-12-07T03:00:00Z"));
    assert_eq!(started(&review, -45, &bangkok), timed("2026-12-07T01:15:00Z", "2026-12-07T03:00:00Z"));
    assert_eq!(
        started(&review, 90, &bangkok),
        timed("2026-12-07T02:45:00Z", "2026-12-07T03:00:00Z"),
        "a quarter hour before its end, at the latest"
    );
    assert_eq!(
        started(&review, -12 * 60, &bangkok),
        timed("2026-12-06T17:00:00Z", "2026-12-07T03:00:00Z"),
        "midnight of its first day, at the earliest"
    );
    let holiday = EventTime::day(date(2026, 12, 7));
    assert_eq!(started(&holiday, 60, &bangkok), holiday, "whole days keep their length");
}

#[test]
fn days_drawn_hold_both_ends_in_either_order() {
    let (monday, wednesday) = (date(2026, 12, 7), date(2026, 12, 9));
    let drawn = EventTime::AllDay { start: monday, end: date(2026, 12, 10) };
    assert_eq!(drawn_days(monday, wednesday), drawn);
    assert_eq!(drawn_days(wednesday, monday), drawn);
    assert_eq!(drawn_days(monday, monday), EventTime::day(monday));
}

#[test]
fn an_event_dropped_into_the_hours_keeps_its_length_or_takes_an_hour() {
    let bangkok = zone("Asia/Bangkok");
    let tuesday = date(2026, 12, 8);
    // 09:00 to 10:30 in Bangkok, on Monday.
    let review = timed("2026-12-07T02:00:00Z", "2026-12-07T03:30:00Z");
    assert_eq!(
        into_hours(&review, tuesday, 14 * 60 + 20, &bangkok),
        timed("2026-12-08T07:15:00Z", "2026-12-08T08:45:00Z"),
        "from the quarter hour dropped on, its zones kept"
    );
    let holiday = EventTime::day(date(2026, 12, 7));
    assert_eq!(
        into_hours(&holiday, tuesday, 9 * 60, &bangkok),
        EventTime::timed(at("2026-12-08T02:00:00Z"), at("2026-12-08T03:00:00Z"), Some("Asia/Bangkok")),
    );
}
