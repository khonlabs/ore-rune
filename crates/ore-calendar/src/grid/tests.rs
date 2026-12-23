use jiff::civil::{Weekday, date};

use super::{is_weekend, month_start, month_weeks, six_weeks, week, week_number, week_start};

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
fn a_month_view_shows_every_week_holding_one_of_its_days() {
    let december = month_weeks(date(2026, 12, 15), Weekday::Monday);
    assert_eq!(december.len(), 5);
    assert_eq!(december[0][0], date(2026, 11, 30));
    assert_eq!(december[4][6], date(2027, 1, 3));
    // February 2027 starts on a Monday and has four weeks exactly.
    assert_eq!(month_weeks(date(2027, 2, 1), Weekday::Monday).len(), 4);
    assert_eq!(month_weeks(date(2026, 8, 1), Weekday::Monday).len(), 6);
    assert_eq!(month_weeks(date(9999, 12, 1), Weekday::Monday).len(), 5, "the last month there is ends too");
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
