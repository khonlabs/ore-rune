//! The days the views lay out: weeks from the person's first weekday, the weeks a month view
//! shows, and the six a year's month shows. Always Gregorian: calendars' events are, and a
//! Buddhist-era year has the same months.

use jiff::civil::{Date, Weekday};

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

/// The weeks a month view shows: every week holding a day of the month, four to six.
pub fn month_weeks(month: Date, first: Weekday) -> Vec<[Date; 7]> {
    let last = month.last_of_month();
    let mut start = week_start(month.first_of_month(), first);
    let mut weeks = Vec::new();
    while start <= last {
        weeks.push(std::array::from_fn(|offset| add_days(start, offset as i32)));
        start = add_days(start, 7);
    }
    weeks
}

/// The six weeks a year's month is drawn with, from the week holding its first day: every month
/// as tall as the longest can be, the days of the months either side filling it out.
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

/// The ISO 8601 number of the week `days` make, taken from its middle day: a week starting on
/// Sunday is numbered as the Monday-to-Sunday week holding most of it.
pub fn week_number(days: &[Date]) -> Option<i8> {
    days.get(days.len() / 2).map(|day| day.iso_week_date().week())
}

#[cfg(test)]
mod tests;
