//! Events in words: when they happen, on the 24-hour clock as the rest of Ore writes them, and
//! the answers an invitation takes; how the calendar's views, its details and an invitation in
//! mail all say them.

use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;

use crate::event::Response;
use crate::layout::{days_of, takes_whole_days};
use crate::time::EventTime;

/// The answers to an invitation, as Ore offers them wherever it asks whether the person is going.
pub const ANSWERS: [(&str, Response); 3] =
    [("Yes", Response::Accepted), ("Maybe", Response::Tentative), ("No", Response::Declined)];

/// An event's `title`, or what one without is called.
pub fn titled(title: &str) -> &str {
    match title.trim() {
        "" => "(No title)",
        title => title,
    }
}

/// When an event happens, in `zone`: `Tuesday 8 December · 09:00 – 09:15` within a day,
/// `Tuesday 8 December` for a whole day, and the run of days or times for one across days. A day
/// in another year than `today` says its year: `3 – 5 Mar 2027`.
pub fn when(time: &EventTime, zone: &TimeZone, today: Date) -> String {
    let (first, last) = days_of(time, zone);
    let this_year = first.year() == today.year() && last.year() == today.year();
    match time {
        _ if takes_whole_days(time, zone) => match first == last {
            true => long_day(first, today),
            false if this_year || first.year() != last.year() => days(first, last),
            false => format!("{} {}", days(first, last), last.year()),
        },
        _ if first == last => format!("{} · {}", long_day(first, today), range(time, zone)),
        EventTime::Timed { start, end, .. } if !this_year => between(*start, *end, zone, "%a %-d %b %Y %H:%M"),
        _ => range(time, zone),
    }
}

/// When an event happens, in `zone`: `09:00 – 10:30` within a day, `09:00` for a moment, `Mon 9 Dec
/// 22:00 – Tue 10 Dec 01:00` across days, `All day` or `9 – 11 Dec` for whole days.
pub fn range(time: &EventTime, zone: &TimeZone) -> String {
    let (first, last) = days_of(time, zone);
    match time {
        EventTime::Timed { start, end, .. } if !takes_whole_days(time, zone) => {
            let format = if first == last { "%H:%M" } else { "%a %-d %b %H:%M" };
            between(*start, *end, zone, format)
        }
        _ if first == last => "All day".to_owned(),
        _ => days(first, last),
    }
}

/// From `start` to `end` in `zone`, each written in `format`; once where they are one moment.
fn between(start: Timestamp, end: Timestamp, zone: &TimeZone, format: &str) -> String {
    let written = |at: Timestamp| at.to_zoned(zone.clone()).strftime(format).to_string();
    if start == end { written(start) } else { format!("{} – {}", written(start), written(end)) }
}

/// A run of days: `9 – 11 Dec`, `30 Nov – 2 Dec`, `30 Dec 2026 – 2 Jan 2027`.
pub fn days(first: Date, last: Date) -> String {
    if first.year() != last.year() {
        format!("{} – {}", first.strftime("%-d %b %Y"), last.strftime("%-d %b %Y"))
    } else if first.month() != last.month() {
        format!("{} – {}", first.strftime("%-d %b"), last.strftime("%-d %b"))
    } else {
        format!("{} – {}", first.day(), last.strftime("%-d %b"))
    }
}

/// A day in full: `Tuesday 8 December`, and `Friday 8 January 2027` in another year than `today`.
fn long_day(day: Date, today: Date) -> String {
    let format = if day.year() == today.year() { "%A %-d %B" } else { "%A %-d %B %Y" };
    day.strftime(format).to_string()
}

#[cfg(test)]
mod tests;
