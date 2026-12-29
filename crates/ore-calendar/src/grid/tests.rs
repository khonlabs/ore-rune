use jiff::civil::{Weekday, date};

use super::{
    counted_month, counted_week, is_weekend, month_count, month_start, six_weeks, week, week_count, week_number,
    week_start,
};
use crate::time::add_days;

#[test]
fn a_week_starts_on_the_persons_first_weekday_and_can_leave_out_the_weekend() {
    // 9 December 2026 is a Wednesday.
    let wednesday = date(2026, 12, 9);
    assert_eq!(week_start(wednesday, Weekday::Monday), date(2026, 12, 7));
    assert_eq!(week_start(wednesday, Weekday::Sunday), date(2026, 12, 6));
    assert_eq!(week_start(date(2026, 12, 6), Weekday::Monday), date(2026, 11, 30));
    assert_eq!(week(wednesday, Weekday::Sunday, true).len(), 7);
    let workweek = week(wednesday, Weekday::Sunday, false);
    assert_eq!(workweek.first(), Some(&date(2026, 12, 7)));
    assert_eq!(workweek.last(), Some(&date(2026, 12, 11)));
    assert!(is_weekend(date(2026, 12, 12)) && !is_weekend(wednesday));
}

#[test]
fn weeks_and_months_are_counted_one_after_another() {
    let wednesday = date(2026, 12, 9);
    for first in [Weekday::Monday, Weekday::Sunday, Weekday::Saturday] {
        let count = week_count(wednesday, first);
        let monday = week_start(wednesday, first);
        assert_eq!(counted_week(count, first), monday, "{first:?}");
        assert_eq!(week_count(monday, first), count, "its first day");
        assert_eq!(counted_week(count + 1, first), add_days(monday, 7));
        assert_eq!(week_count(add_days(monday, -1), first), count - 1, "the day before is the week before's");
    }
    assert_eq!(week_count(date(1999, 12, 1), Weekday::Monday), -4, "before the one they are counted from");
    assert_eq!(counted_month(month_count(wednesday)), date(2026, 12, 1));
    assert_eq!((month_count(date(2000, 1, 31)), month_count(date(1999, 12, 31))), (0, -1));
    assert_eq!(counted_month(-1), date(1999, 12, 1));
}

#[test]
fn counting_past_the_days_there_are_stops_at_the_last() {
    let last = week_count(date(9999, 12, 31), Weekday::Monday);
    assert_eq!(counted_week(last, Weekday::Monday), date(9999, 12, 27));
    assert_eq!(counted_week(last + 1000, Weekday::Monday), date(9999, 12, 31));
}

#[test]
fn a_years_month_always_has_six_weeks_from_the_one_holding_its_first_day() {
    // 1 February 2026 is a Sunday: a Sunday-first month starts on it, a Monday-first one the
    // Monday before.
    let sunday_first = six_weeks(date(2026, 2, 14), Weekday::Sunday);
    assert_eq!((sunday_first[0][0], sunday_first[5][6]), (date(2026, 2, 1), date(2026, 3, 14)));
    let monday_first = six_weeks(date(2026, 2, 14), Weekday::Monday);
    assert_eq!((monday_first[0][0], monday_first[5][6]), (date(2026, 1, 26), date(2026, 3, 8)));
    let days: Vec<_> = monday_first.iter().flatten().collect();
    assert!(days.windows(2).all(|pair| pair[0].tomorrow().ok() == Some(*pair[1])), "one day after another");
}

#[test]
fn months_step_from_their_first_day_and_weeks_are_numbered_by_their_middle() {
    assert_eq!(month_start(date(2026, 12, 31), 2), date(2027, 2, 1));
    assert_eq!(month_start(date(2026, 3, 31), -1), date(2026, 2, 1));
    // The Sunday-first week of 27 December 2026 holds Thursday 31 December: ISO week 53.
    assert_eq!(week_number(&week(date(2026, 12, 28), Weekday::Sunday, true)), Some(53));
    assert_eq!(week_number(&week(date(2027, 1, 4), Weekday::Monday, true)), Some(1));
    assert_eq!(week_number(&[]), None);
}
