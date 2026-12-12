//! The times the person gives events by hand, dragging them on the calendar or nudging them from
//! the keyboard: moved whole, made longer or shorter from either edge, drawn new across a day's
//! hours or across whole days, or carried between the hours and the whole days. Every move is read
//! on the clocks of the zone the calendar shows, so an event dropped on the 10:00 line starts at
//! 10:00 there, a daylight-saving change or not; and every one lands on a quarter hour of the grid
//! it was made on.

use std::cmp::Ordering;

use jiff::civil::{Date, DateTime, Time};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};

use crate::layout::{MINUTES_PER_DAY, days_of};
use crate::time::{EventTime, add_days, instant, start_of};

/// A quarter hour, in minutes: how far a drag or a nudge moves an event at a time, and how short
/// one made or shortened by hand may be.
pub const QUARTER_HOUR: i32 = 15;

/// `time` moved `days` days and `minutes` minutes on (back, when negative) on the clocks of
/// `zone`, as long as it was. A day on keeps the time of day across a daylight-saving change;
/// whole days move by days alone.
pub fn moved(time: &EventTime, days: i32, minutes: i32, zone: &TimeZone) -> EventTime {
    match time {
        EventTime::AllDay { start, end } => {
            EventTime::AllDay { start: add_days(*start, days), end: add_days(*end, days) }
        }
        EventTime::Timed { start, end, zone: start_zone, end_zone } => {
            let to = on_the_clock(*start, days, minutes, zone);
            EventTime::Timed {
                start: to,
                end: to.saturating_add(end.duration_since(*start)).unwrap_or(to),
                zone: start_zone.clone(),
                end_zone: end_zone.clone(),
            }
        }
    }
}

/// `time` made `minutes` longer (shorter, when negative) from its end, on the clocks of `zone`:
/// never shorter than a quarter hour, nor past the end of the day it ends on, where the edge that
/// was dragged stops. Whole days keep their length.
pub fn lengthened(time: &EventTime, minutes: i32, zone: &TimeZone) -> EventTime {
    let EventTime::Timed { start, end, zone: start_zone, end_zone } = time else { return time.clone() };
    let (_, last) = days_of(time, zone);
    let shortest = start.saturating_add(SignedDuration::from_mins(QUARTER_HOUR.into())).unwrap_or(*start);
    let latest = start_of(add_days(last, 1), zone).max(shortest);
    let to = on_the_clock(*end, 0, minutes, zone).clamp(shortest, latest);
    EventTime::Timed { start: *start, end: to, zone: start_zone.clone(), end_zone: end_zone.clone() }
}

/// `time` made `minutes` later (earlier, when negative) from its start, on the clocks of `zone`,
/// its end staying put: never shorter than a quarter hour, nor before the start of the day it
/// starts on, where the edge that was dragged stops. Whole days keep their length.
pub fn started(time: &EventTime, minutes: i32, zone: &TimeZone) -> EventTime {
    let EventTime::Timed { start, end, zone: start_zone, end_zone } = time else { return time.clone() };
    let (first, _) = days_of(time, zone);
    let latest = end.saturating_sub(SignedDuration::from_mins(QUARTER_HOUR.into())).unwrap_or(*end);
    let earliest = start_of(first, zone).min(latest);
    let from = on_the_clock(*start, 0, minutes, zone).clamp(earliest, latest);
    EventTime::Timed { start: from, end: *end, zone: start_zone.clone(), end_zone: end_zone.clone() }
}

/// The whole days drawn from `from` to `to`, in either order: both days and every one between.
pub fn drawn_days(from: Date, to: Date) -> EventTime {
    EventTime::AllDay { start: from.min(to), end: add_days(from.max(to), 1) }
}

/// The time drawn across `day`'s hours from minute `from` to minute `to` of its clock in `zone`,
/// in either order: every quarter hour the drag touched, at least one, and within the day. Written
/// in `zone`.
pub fn drawn(day: Date, from: i32, to: i32, zone: &TimeZone) -> EventTime {
    let first = quarter_of(from.min(to));
    let past = (from.max(to).clamp(0, MINUTES_PER_DAY) + QUARTER_HOUR - 1) / QUARTER_HOUR * QUARTER_HOUR;
    let past = past.max(first + QUARTER_HOUR);
    let at = |minute: i32| match minute {
        MINUTES_PER_DAY => start_of(add_days(day, 1), zone),
        minute => instant(minute_of(day, minute), zone),
    };
    let start = at(first);
    // Across the hour the clocks skip, the quarter's both ends read after the gap.
    let shortest = start.saturating_add(SignedDuration::from_mins(QUARTER_HOUR.into())).unwrap_or(start);
    EventTime::timed(start, at(past).max(shortest), zone.iana_name())
}

/// `time` dropped among the hours of `day`, from the quarter hour minute `minute` of its clock in
/// `zone` falls in, as an all-day event dragged into the hours becomes one with a time: as long as
/// it was when it had a time, an hour ([`DROPPED_INTO_HOURS`]) when it had whole days.
pub fn into_hours(time: &EventTime, day: Date, minute: i32, zone: &TimeZone) -> EventTime {
    let start = quarter_start(day, minute, zone);
    let length = match time {
        EventTime::AllDay { .. } => SignedDuration::from_mins(DROPPED_INTO_HOURS.into()),
        EventTime::Timed { start, end, .. } => end.duration_since(*start),
    };
    let end = start.saturating_add(length).unwrap_or(start);
    match time {
        EventTime::Timed { zone: start_zone, end_zone, .. } => {
            EventTime::Timed { start, end, zone: start_zone.clone(), end_zone: end_zone.clone() }
        }
        EventTime::AllDay { .. } => EventTime::timed(start, end, zone.iana_name()),
    }
}

/// How long an event of whole days becomes dropped into the hours, in minutes: an hour, as Google
/// Calendar and Apple Calendar make it.
pub const DROPPED_INTO_HOURS: i32 = 60;

/// The start of the quarter hour of `day` that minute `minute` of its clock in `zone` falls in:
/// where a new event placed there starts.
pub fn quarter_start(day: Date, minute: i32, zone: &TimeZone) -> Timestamp {
    instant(minute_of(day, quarter_of(minute)), zone)
}

/// The first minute of the quarter hour of a day that `minute` falls in, the day's first or last
/// quarter for a minute before or past it.
fn quarter_of(minute: i32) -> i32 {
    minute.clamp(0, MINUTES_PER_DAY - QUARTER_HOUR) / QUARTER_HOUR * QUARTER_HOUR
}

/// `at` moved `days` days and `minutes` minutes on (back, when negative) on the clocks of `zone`:
/// days move its date and minutes its clock, so a day on and a quarter hour back is both. Read back
/// as calendars read a time ([`instant`]), but never against the move: a time the clocks skip or
/// show twice is read on whichever side keeps an earlier move earlier and a later one later, so a
/// quarter hour before 03:00 on the morning the clocks spring forward is 01:45, not 03:45.
fn on_the_clock(at: Timestamp, days: i32, minutes: i32, zone: &TimeZone) -> Timestamp {
    let local = zone.to_datetime(at);
    let day = add_days(local.date(), days).to_datetime(local.time());
    let to = day.checked_add(SignedDuration::from_mins(minutes.into())).unwrap_or(day);
    let usual = instant(to, zone);
    match to.cmp(&local) {
        Ordering::Equal => at,
        Ordering::Greater if usual <= at => zone.to_ambiguous_timestamp(to).later().unwrap_or(usual),
        Ordering::Less if usual >= at => zone.to_ambiguous_timestamp(to).earlier().unwrap_or(usual),
        Ordering::Greater | Ordering::Less => usual,
    }
}

/// Minute `minute` of `day`, as its clock shows it.
fn minute_of(day: Date, minute: i32) -> DateTime {
    let time = Time::midnight().saturating_add(SignedDuration::from_mins(minute.into()));
    day.to_datetime(time)
}

#[cfg(test)]
mod tests;
