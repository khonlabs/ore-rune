use jiff::civil::{Date, date};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};

use super::SeriesMove;
use crate::recurrence::Recurrence;
use crate::time::{EventTime, InstanceStart, Window};

fn zone(name: &str) -> TimeZone {
    TimeZone::get(name).unwrap()
}

fn recurrence(lines: &[&str]) -> Recurrence {
    Recurrence { lines: lines.iter().map(|line| (*line).to_owned()).collect() }
}

/// An hour from `start`, written in `zone`.
fn hour_at(start: &str, zone: &str) -> EventTime {
    let start: Timestamp = start.parse().unwrap();
    EventTime::timed(start, start + SignedDuration::from_hours(1), Some(zone))
}

/// The recurrence of a series first at `from`, moved whole with its first event to `to`.
fn moved(lines: &Recurrence, from: &EventTime, to: &EventTime, zone: &TimeZone) -> Recurrence {
    SeriesMove::new(from, lines, from, to, zone).recurrence()
}

/// How many instances a series first at `time` has in `zone` by the end of January 2027.
fn count(lines: &Recurrence, time: &EventTime, zone: &TimeZone) -> usize {
    let window = Window::days(date(2026, 1, 1), date(2027, 1, 31), zone);
    let starts = lines.starts(time.instance_start(), zone, SignedDuration::ZERO, window).into_iter();
    starts.filter(|start| start.first_moment(zone) < window.end).count()
}

/// Where a series of all-day events first on `first`, repeating by `lines`, has them by the end of
/// January 2027 once the one on `from` is dropped on `to` with all its events; and its rule then.
fn dropped(lines: &[&str], first: Date, from: Date, to: Date) -> (Vec<Date>, String) {
    let utc = TimeZone::UTC;
    let by =
        SeriesMove::new(&EventTime::day(first), &recurrence(lines), &EventTime::day(from), &EventTime::day(to), &utc);
    let after = by.recurrence();
    let window = Window::days(date(2026, 11, 1), date(2027, 1, 31), &utc);
    let starts = after.starts(by.time().instance_start(), &utc, SignedDuration::ZERO, window).into_iter();
    let days = starts.filter(|start| start.first_moment(&utc) < window.end).filter_map(|start| match start {
        InstanceStart::Day(day) => Some(day),
        InstanceStart::At(_) => None,
    });
    (days.collect(), after.lines[0].clone())
}

/// Days of December 2026, whose first Monday is the 7th.
fn december(days: &[i8]) -> Vec<Date> {
    days.iter().map(|&day| date(2026, 12, day)).collect()
}

#[test]
fn a_weekly_series_goes_as_many_days_on_with_every_weekday_it_has() {
    let monday = date(2026, 12, 7);
    let (days, rule) =
        dropped(&["RRULE:FREQ=WEEKLY;COUNT=5;BYDAY=MO,WE,FR"], monday, date(2026, 12, 9), date(2026, 12, 10));
    assert_eq!((days, rule.as_str()), (december(&[8, 10, 12, 15, 17]), "RRULE:FREQ=WEEKLY;COUNT=5;BYDAY=TU,TH,SA"));
    // Mondays and Sundays of every other week that starts on Monday, the Sunday six days later; a day
    // on, the Monday after it is still of the same week.
    let (days, rule) =
        dropped(&["RRULE:FREQ=WEEKLY;INTERVAL=2;COUNT=4;BYDAY=MO,SU"], monday, monday, date(2026, 12, 8));
    assert_eq!(days[..3], december(&[8, 14, 22]));
    assert_eq!(rule, "RRULE:FREQ=WEEKLY;INTERVAL=2;COUNT=4;BYDAY=TU,MO;WKST=TU");
}

#[test]
fn a_series_on_one_day_of_the_month_goes_to_the_day_its_event_was_dropped_on() {
    // January's first Monday to its first Tuesday; December's comes six days before its Monday.
    let mondays = ["RRULE:FREQ=MONTHLY;BYDAY=1MO;UNTIL=20270110", "EXDATE;VALUE=DATE:20261207"];
    let (days, rule) = dropped(&mondays[..1], date(2026, 12, 7), date(2027, 1, 4), date(2027, 1, 5));
    assert_eq!(
        (days, rule.as_str()),
        (vec![date(2026, 12, 1), date(2027, 1, 5)], "RRULE:FREQ=MONTHLY;UNTIL=20270105;BYDAY=1TU")
    );
    let (days, _) = dropped(&mondays, date(2026, 12, 7), date(2027, 1, 4), date(2027, 1, 5));
    assert_eq!(days, [date(2027, 1, 5)], "the one deleted stays so");

    // The 30th to the 1st of the month after: two days later than January's, one than November's.
    let (days, rule) = dropped(&["RRULE:FREQ=MONTHLY"], date(2026, 11, 30), date(2027, 1, 30), date(2027, 2, 1));
    assert_eq!((days, rule.as_str()), (vec![date(2026, 12, 1), date(2027, 1, 1)], "RRULE:FREQ=MONTHLY"));

    // A yearly day that names no month goes on in the month it is dropped in.
    let (days, rule) =
        dropped(&["RRULE:FREQ=YEARLY;BYMONTHDAY=30"], date(2026, 11, 30), date(2026, 11, 30), date(2026, 12, 2));
    assert_eq!((days, rule.as_str()), (december(&[2]), "RRULE:FREQ=YEARLY;BYMONTHDAY=2"));

    // The last day to the one before it.
    let (days, rule) =
        dropped(&["RRULE:FREQ=MONTHLY;BYMONTHDAY=-1"], date(2026, 11, 30), date(2027, 2, 28), date(2027, 2, 27));
    let before_the_last = vec![date(2026, 11, 29), date(2026, 12, 30), date(2027, 1, 30)];
    assert_eq!((days, rule.as_str()), (before_the_last, "RRULE:FREQ=MONTHLY;BYMONTHDAY=-2"));

    // The 30th to the 31st, which November hasn't: every other month still has the one dropped.
    let (days, _) =
        dropped(&["RRULE:FREQ=MONTHLY;INTERVAL=2"], date(2026, 11, 30), date(2027, 1, 30), date(2027, 1, 31));
    assert_eq!(days, [date(2027, 1, 31)]);
}

#[test]
fn a_rule_whose_days_say_something_of_their_own_stays_on_them() {
    let monday = date(2026, 12, 7);
    for (rule, day) in [
        ("RRULE:FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR", monday),
        ("RRULE:FREQ=DAILY;BYMONTH=12", monday),
        ("RRULE:FREQ=MONTHLY;BYMONTHDAY=7,21", monday),
        ("RRULE:FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1", date(2026, 12, 31)),
        ("RRULE:FREQ=YEARLY;BYWEEKNO=50", monday),
    ] {
        let (before, _) = dropped(&[rule], day, day, day);
        assert_eq!(dropped(&[rule], day, day, day.tomorrow().unwrap()), (before, rule.to_owned()));
    }
}

#[test]
fn a_line_that_says_the_same_of_the_series_moved_stays_as_written() {
    // Monday 7 December 2026 to the Tuesday after.
    let (monday, tuesday) = (EventTime::day(date(2026, 12, 7)), EventTime::day(date(2026, 12, 8)));
    for stays in ["RRULE:FREQ=DAILY;X-OWN=kept", "X-SOMETHING:else"] {
        assert_eq!(moved(&recurrence(&[stays]), &monday, &tuesday, &TimeZone::UTC).lines, [stays]);
    }
    let still = recurrence(&["RRULE:FREQ=MONTHLY;BYDAY=1MO;X-OWN=kept", "EXDATE;TZID=UTC;VALUE=DATE:20270104"]);
    assert_eq!(moved(&still, &monday, &monday, &TimeZone::UTC), still);
}

#[test]
fn an_instance_deleted_from_a_series_stays_deleted_when_the_series_moves() {
    let bangkok = zone("Asia/Bangkok");
    // Mondays at 09:00, the 14th left out and Friday the 18th at 13:00 added; moved to Tuesdays at 10:30.
    let series = recurrence(&[
        "RRULE:FREQ=WEEKLY;COUNT=4;BYDAY=MO",
        "EXDATE;TZID=Asia/Bangkok:20261214T090000",
        "RDATE;TZID=Asia/Bangkok:20261218T130000",
    ]);
    let (from, to) = (hour_at("2026-12-07T02:00:00Z", "Asia/Bangkok"), hour_at("2026-12-08T03:30:00Z", "Asia/Bangkok"));
    let after = moved(&series, &from, &to, &bangkok);
    assert_eq!(
        after.lines,
        ["RRULE:FREQ=WEEKLY;COUNT=4;BYDAY=TU", "EXDATE:20261215T033000Z", "RDATE:20261219T073000Z"],
        "the one added stays as far from the series' time"
    );
    assert_eq!(count(&after, &to, &bangkok), count(&series, &from, &bangkok));
    assert_eq!(moved(&after, &to, &from, &bangkok).lines[1..], ["EXDATE:20261214T020000Z", "RDATE:20261218T060000Z"]);
    let chosen = recurrence(&["RRULE:FREQ=DAILY", "EXDATE;TZID=Asia/Bangkok:20261214T090000"]);
    assert_eq!(
        SeriesMove::new(&from, &series, &from, &to, &bangkok).moving_dates(&chosen).lines,
        ["RRULE:FREQ=DAILY", "EXDATE:20261215T033000Z"],
        "a rule chosen for where it goes stays"
    );
}

#[test]
fn a_series_that_ends_has_as_many_instances_once_moved() {
    let bangkok = zone("Asia/Bangkok");
    // Daily at 09:00 until the 10th's, by its own moment.
    let series = recurrence(&["RRULE:FREQ=DAILY;UNTIL=20261210T020000Z"]);
    let from = hour_at("2026-12-07T02:00:00Z", "Asia/Bangkok");
    assert_eq!(count(&series, &from, &bangkok), 4);
    for (to, until) in [
        ("2026-12-07T03:00:00Z", "RRULE:FREQ=DAILY;UNTIL=20261210T165959Z"),
        ("2026-12-09T02:00:00Z", "RRULE:FREQ=DAILY;UNTIL=20261212T165959Z"),
        ("2026-12-07T01:00:00Z", "RRULE:FREQ=DAILY;UNTIL=20261210T020000Z"),
    ] {
        let to = hour_at(to, "Asia/Bangkok");
        let after = moved(&series, &from, &to, &bangkok);
        assert_eq!((after.lines[0].as_str(), count(&after, &to, &bangkok)), (until, 4), "{to:?}");
    }
    // Ended by the split of 11 December at 09:00, and moved two hours earlier: still not on the 11th.
    let ended = recurrence(&["RRULE:FREQ=DAILY;UNTIL=20261211T015959Z"]);
    let earlier = hour_at("2026-12-07T00:00:00Z", "Asia/Bangkok");
    assert_eq!(count(&moved(&ended, &from, &earlier, &bangkok), &earlier, &bangkok), 4);
}

#[test]
fn a_series_made_whole_days_or_given_a_time_ends_and_leaves_out_days_as_its_kind_is_written() {
    let bangkok = zone("Asia/Bangkok");
    let day = |day: i8| -> Date { date(2026, 12, day) };
    let timed = recurrence(&["RRULE:FREQ=DAILY;UNTIL=20261210T165959Z", "EXDATE:20261208T020000Z"]);
    let whole = recurrence(&["RRULE:FREQ=DAILY;UNTIL=20261210", "EXDATE;VALUE=DATE:20261208"]);
    let (at_nine, all_day) = (hour_at("2026-12-07T02:00:00Z", "Asia/Bangkok"), EventTime::day(day(7)));
    assert_eq!(moved(&timed, &at_nine, &all_day, &bangkok), whole);
    assert_eq!(moved(&whole, &all_day, &at_nine, &bangkok), timed);
    assert_eq!(count(&whole, &all_day, &bangkok), 3);
    assert_eq!(all_day.instance_start(), InstanceStart::Day(day(7)));
}
