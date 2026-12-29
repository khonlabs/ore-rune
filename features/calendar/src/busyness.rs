//! How busy each day is: the events on it, counted for the sidebar's month to dot its days and for
//! the year to shade them by, as Apple Calendar's year view does. Counted from the store as it is
//! now and kept until the calendars, the zone, the days or the choice to show declined invitations
//! change.

use std::collections::BTreeMap;
use std::rc::Rc;

use jiff::civil::Date;
use jiff::tz::TimeZone;
use ore_calendar::layout::days_of;
use ore_calendar::store::CalendarStore;
use ore_calendar::time::Window;
use rune::Selector;

use crate::drawn::is_event;
use crate::kept::{Kept, Source};

/// The events on each day that has any.
pub(crate) type Counts = BTreeMap<Date, u32>;

/// The counts the window shows at once, each kept on its own: the sidebar's month, and the years in
/// sight beside it.
#[derive(Default)]
pub(crate) struct Busyness {
    month: Selector<Counts>,
    years: Kept<i16, Counts>,
}

impl Busyness {
    /// The events on each day of `month`'s month.
    pub(crate) fn month(&self, store: &CalendarStore, month: Date, zone: &TimeZone, declined: bool) -> Rc<Counts> {
        counted(&self.month, store, (month.first_of_month(), month.last_of_month()), zone, declined)
    }

    /// The events on each day of `day`'s year.
    pub(crate) fn year(&self, store: &CalendarStore, day: Date, zone: &TimeZone, declined: bool) -> Rc<Counts> {
        self.years.part(Source::new(store, zone, declined), day.year(), || {
            count(store, day.first_of_year(), day.last_of_year(), zone, declined)
        })
    }

    /// Lets go of the counts of the years far from `day`'s.
    pub(crate) fn keep_years_near(&self, day: Date) {
        self.years.keep(|year| year.abs_diff(day.year()) <= 1);
    }
}

/// The events on each of the days `first` through `last`, kept in `selector`.
fn counted(
    selector: &Selector<Counts>,
    store: &CalendarStore,
    (first, last): (Date, Date),
    zone: &TimeZone,
    declined: bool,
) -> Rc<Counts> {
    let key = (store.revision(), first, last, zone.iana_name(), declined);
    selector.get_or_compute(key, || count(store, first, last, zone, declined))
}

/// The events the calendar draws on each of the days `first` through `last`, in `zone`: one lasting
/// several days counts on each of them; declined invitations only while they show.
pub(crate) fn count(store: &CalendarStore, first: Date, last: Date, zone: &TimeZone, declined: bool) -> Counts {
    let mut counts = Counts::new();
    let occurrences = store.occurrences(Window::days(first, last, zone), zone);
    for occurrence in occurrences.iter().filter(|occurrence| is_event(occurrence, declined)) {
        let (start, end) = days_of(&occurrence.time, zone);
        // The days asked for alone: an event lasting a whole term would otherwise count on every
        // day of it.
        let mut day = start.max(first);
        while day <= end.min(last) {
            *counts.entry(day).or_default() += 1;
            let Ok(next) = day.tomorrow() else { break };
            day = next;
        }
    }
    counts
}

/// How strongly the year shades a day, by the events on it: one, two, three or four, five or more.
/// Each a flat wash of the accent, the strongest still faint enough for the day's number, in ink,
/// to read on it at 4.5:1 with the pointer over it, in either appearance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Heat {
    One,
    Two,
    Few,
    Many,
}

impl Heat {
    /// The heat of a day with `events`; none for a free day.
    pub(crate) fn of(events: u32) -> Option<Self> {
        match events {
            0 => None,
            1 => Some(Self::One),
            2 => Some(Self::Two),
            3 | 4 => Some(Self::Few),
            _ => Some(Self::Many),
        }
    }

    /// How much of the accent it lays on the day.
    pub(crate) fn alpha(self) -> f32 {
        match self {
            Self::One => 0.10,
            Self::Two => 0.18,
            Self::Few => 0.26,
            Self::Many => 0.35,
        }
    }
}

#[cfg(test)]
mod tests;
