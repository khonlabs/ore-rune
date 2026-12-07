//! What of each calendar's past before the [`HORIZON`] was read since Ore opened. A page the
//! person goes to that reaches back past it has each calendar they see read for the stretch before
//! it, once, a month at a time: stepping day by day through an old month reads it once, and a
//! year's page reads only the months not read yet. Months are UTC's, the same wherever the person
//! is.

use std::collections::BTreeSet;

use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;

use super::HORIZON;
use crate::calendar::CalendarId;
use crate::time::{Window, start_of};

/// The months before the horizon each calendar was read for since Ore opened.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Past {
    /// Each by its calendar and its first day.
    read: BTreeSet<(CalendarId, Date)>,
}

impl Past {
    /// The reads that bring in what `window` holds before the horizon at `now` for each of
    /// `calendars`: each run of months the calendar wasn't read for, nor is being (`reading`), as one
    /// stretch that ends at the horizon at the latest. None when `window` is all after it.
    pub fn wanted(
        &self,
        calendars: &[CalendarId],
        window: Window,
        now: Timestamp,
        reading: &[(CalendarId, Window)],
    ) -> Vec<(CalendarId, Window)> {
        let horizon = now - HORIZON;
        let months = months(Window::new(window.start, window.end.min(horizon)));
        let mut wanted = Vec::new();
        for &calendar in calendars {
            let mut run: Option<Window> = None;
            for &month in &months {
                let start = month_start(month);
                let read = self.read.contains(&(calendar, month))
                    || reading.iter().any(|(being, stretch)| *being == calendar && stretch.contains(start));
                if read {
                    wanted.extend(run.take().map(|run| (calendar, run)));
                } else {
                    let end = month_end(month).min(horizon);
                    run = Some(Window::new(run.map_or(start, |run| run.start), end));
                }
            }
            wanted.extend(run.map(|run| (calendar, run)));
        }
        wanted
    }

    /// `calendar` was read for `stretch`, which [`wanted`](Self::wanted) gave: its months aren't
    /// asked for again.
    pub fn read(&mut self, calendar: CalendarId, stretch: Window) {
        self.read.extend(months(stretch).into_iter().map(|month| (calendar, month)));
    }
}

/// The months `window` touches, each by its first day.
fn months(window: Window) -> Vec<Date> {
    let mut months = Vec::new();
    if window.end <= window.start {
        return months;
    }
    let mut month = window.start.to_zoned(TimeZone::UTC).date().first_of_month();
    while month_start(month) < window.end {
        months.push(month);
        let Ok(next) = month.last_of_month().tomorrow() else { break };
        month = next;
    }
    months
}

/// The first moment of the month that starts on `month`.
fn month_start(month: Date) -> Timestamp {
    start_of(month, &TimeZone::UTC)
}

/// The first moment after the month that starts on `month`.
fn month_end(month: Date) -> Timestamp {
    month.last_of_month().tomorrow().map_or(Timestamp::MAX, month_start)
}

#[cfg(test)]
mod tests;
