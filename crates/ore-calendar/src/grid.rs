//! The days the views lay out: weeks from the person's first weekday, counted one after another, as
//! months are, for a month and a year view that go on without end, and the six a small month shows. Always Gregorian: calendars'
//! events are, and a Buddhist-era year has the same months.

use jiff::civil::{Date, Weekday, date};

use crate::time::add_days;

/// The first day of the week holding `day`, weeks starting on `first`.
pub fn week_start(day: Date, first: Weekday) -> Date {
    add_days(day, -i32::from(day.weekday().since(first)))
}

/// The week holding `day`, starting on `first`, without Saturday and Sunday unless `weekends`.
pub fn week(day: Date, first: Weekday, weekends: bool) -> Vec<Date> {
    let start = week_start(day, first);
    (0..7).map(|offset| add_days(start, offset)).filter(|&day| weekends || !is_weekend(day)).collect()
}

/// The week and the month the others are counted from hold this day.
const COUNTED_FROM: Date = date(2000, 1, 1);

/// How many weeks after the one of 1 January 2000 the week holding `day` is, before it when
/// negative, weeks starting on `first`.
pub fn week_count(day: Date, first: Weekday) -> i32 {
    let days = week_start(COUNTED_FROM, first).until(day).map_or(0, |span| span.get_days());
    days.div_euclid(7)
}

/// The first day of the week `count` weeks after the one of 1 January 2000 ([`week_count`]).
pub fn counted_week(count: i32, first: Weekday) -> Date {
    add_days(week_start(COUNTED_FROM, first), count.saturating_mul(7))
}

/// The six weeks a small month is drawn with, the year's and the sidebar's, from the week holding its
/// first day: every month as tall as the longest can be, the days of the months either side filling
/// it out.
pub fn six_weeks(month: Date, first: Weekday) -> [[Date; 7]; 6] {
    let start = week_start(month.first_of_month(), first);
    std::array::from_fn(|week| std::array::from_fn(|day| add_days(start, (week * 7 + day) as i32)))
}

/// Saturday and Sunday.
pub fn is_weekend(day: Date) -> bool {
    matches!(day.weekday(), Weekday::Saturday | Weekday::Sunday)
}

/// The first day of the month holding `day`, `months` months on.
pub fn month_start(day: Date, months: i32) -> Date {
    let first = day.first_of_month();
    first.checked_add(jiff::Span::new().months(months)).unwrap_or(first)
}

/// How many months after January 2000 the month holding `day` is, before it when negative.
pub fn month_count(day: Date) -> i32 {
    let years = i32::from(day.year()) - i32::from(COUNTED_FROM.year());
    12 * years + i32::from(day.month()) - 1
}

/// The first day of the month `count` months after January 2000 ([`month_count`]).
pub fn counted_month(count: i32) -> Date {
    month_start(COUNTED_FROM, count)
}

/// The ISO 8601 number of the week `days` make, taken from its middle day: a week starting on
/// Sunday is numbered as the Monday-to-Sunday week holding most of it.
pub fn week_number(days: &[Date]) -> Option<i8> {
    days.get(days.len() / 2).map(|day| day.iso_week_date().week())
}

#[cfg(test)]
mod tests;
