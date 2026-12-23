//! How taken people's time is: when someone's events have them busy, and when guests are free
//! (finding a time).

use std::collections::BTreeMap;
use std::ops::Range;

use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};

use crate::event::{Availability, Event, Kind, Response};
use crate::occurrence::Occurrence;
use crate::time::{Window, add_days, instant, start_of};

/// Whether `event` takes the time of whoever's calendar it is on: not marked free, not declined,
/// not where they work from.
pub fn takes_time(event: &Event) -> bool {
    event.availability != Availability::Free
        && event.my_response() != Some(Response::Declined)
        && !matches!(event.kind, Kind::WorkingLocation(_))
}

/// When `occurrences` have whoever's calendar they are on busy within `window`, as a calendar
/// service tells others: those that take time, cut to the window, overlaps joined, in order. A
/// moment takes none, and an all-day one's days are read in `zone`.
pub fn busy_times(occurrences: &[Occurrence], window: Window, zone: &TimeZone) -> Vec<Window> {
    let mut times: Vec<Window> = occurrences
        .iter()
        .filter(|occurrence| takes_time(&occurrence.event))
        .map(|occurrence| occurrence.time.window(zone))
        .map(|time| Window::new(time.start.max(window.start), time.end.min(window.end)))
        .filter(|time| time.start < time.end)
        .collect();
    times.sort_by_key(|time| time.start);
    let mut joined: Vec<Window> = Vec::with_capacity(times.len());
    for time in times {
        match joined.last_mut() {
            Some(last) if time.start <= last.end => last.end = last.end.max(time.end),
            _ => joined.push(time),
        }
    }
    joined
}

/// Asking when people are busy over `window`: each by the id their calendar's service knows them
/// by, an address or a calendar's id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BusyQuery {
    pub people: Vec<String>,
    pub window: Window,
}

/// When each person asked about is busy, by the id they were asked by.
pub type BusyTimes = BTreeMap<String, FreeBusy>;

/// Someone's time as their calendar shows it to others.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FreeBusy {
    /// When they are busy.
    Busy(Vec<Window>),
    /// Their calendar isn't shared with the account, or its service couldn't say.
    Unknown,
}

impl FreeBusy {
    /// The busy time with `window` taken out: what an event being moved leaves of its guests'
    /// busy time. Calendars join busy times that overlap, so another event's time goes with it
    /// where the two overlap.
    pub fn excluding(&self, window: Window) -> FreeBusy {
        let Self::Busy(times) = self else { return Self::Unknown };
        let rest = times.iter().flat_map(|busy| {
            if busy.start >= window.end || busy.end <= window.start {
                return vec![*busy];
            }
            let before = (busy.start < window.start).then(|| Window::new(busy.start, window.start));
            let after = (busy.end > window.end).then(|| Window::new(window.end, busy.end));
            before.into_iter().chain(after).collect()
        });
        Self::Busy(rest.collect())
    }
}

/// Times `length` long within `hours` of `day` (from 9 to 17, say; 24 runs to midnight), on the
/// quarter hour, when nobody in `people` is busy, the earliest first, at most `limit`, none
/// starting before `after`. People whose time can't be seen hold nothing up.
pub fn free_slots(
    people: &[FreeBusy],
    day: Date,
    hours: Range<i8>,
    length: SignedDuration,
    zone: &TimeZone,
    limit: usize,
    after: Option<Timestamp>,
) -> Vec<Window> {
    let busy: Vec<Window> = people
        .iter()
        .filter_map(|person| match person {
            FreeBusy::Busy(times) => Some(times.iter().copied()),
            FreeBusy::Unknown => None,
        })
        .flatten()
        .collect();
    let at_hour = |hour: i8| match Time::new(hour, 0, 0, 0) {
        Ok(time) => instant(day.to_datetime(time), zone),
        Err(_) => start_of(add_days(day, 1), zone),
    };
    let (open, close) = (at_hour(hours.start.clamp(0, 24)), at_hour(hours.end.clamp(0, 24)));
    let mut start = after.map_or(open, |after| open.max(next_quarter(after)));
    let mut slots = Vec::new();
    while slots.len() < limit {
        let Ok(end) = start.checked_add(length) else { break };
        if end > close {
            break;
        }
        let clash = busy.iter().filter(|busy| busy.start < end && busy.end > start).map(|busy| busy.end).max();
        match clash {
            // Past the busy time it ran into, on the next quarter hour.
            Some(busy_until) => start = next_quarter(busy_until),
            None => {
                slots.push(Window::new(start, end));
                start = next_quarter(end);
            }
        }
    }
    slots
}

/// `at`, or the next quarter hour after it.
fn next_quarter(at: Timestamp) -> Timestamp {
    const QUARTER: i64 = 15 * 60;
    let seconds = at.as_second() + i64::from(at.subsec_nanosecond() > 0);
    let rounded = seconds.div_euclid(QUARTER) * QUARTER + if seconds.rem_euclid(QUARTER) > 0 { QUARTER } else { 0 };
    Timestamp::from_second(rounded).unwrap_or(at)
}

#[cfg(test)]
mod tests;
