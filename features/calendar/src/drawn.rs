//! A page's events sorted out once, as its views draw them: each day's, bars across the days for
//! all-day events and long ones among them, and where the person works each day, which the day and
//! week views write under the date rather than draw as an event. The keyboard goes through the
//! events in the order the days list them.

use jiff::civil::Date;
use jiff::tz::TimeZone;
use ore_calendar::event::{EventId, Kind, WorkPlace};
use ore_calendar::layout::{days_of, is_spanning};
use ore_calendar::occurrence::Occurrence;

use crate::look::Answer;

/// The events of a page, sorted out for drawing.
#[derive(Clone, Debug, Default)]
pub(crate) struct Drawn {
    /// Each once, in the order a day lists them: all-day first, then by start, longer before
    /// shorter.
    events: Vec<Occurrence>,
    /// Those drawn as bars across the days, by their places in `events`: all-day ones, and timed
    /// ones a day or longer.
    spanning: Vec<usize>,
    /// Each day's, by the day's place on the page: one over several days is on each it reaches.
    days: Vec<Vec<usize>>,
    /// Where the person works each day, by the day's place on the page.
    pub places: Vec<Option<WorkPlace>>,
    /// The order the keyboard goes through them: day by day, as each day lists them, one on several
    /// days on its first.
    order: Vec<EventId>,
}

impl Drawn {
    /// `occurrences`, in the order a day lists them, sorted out for the page of `days` (in order),
    /// read in `zone`. Declined events stay only while the person shows them.
    pub(crate) fn new(occurrences: Vec<Occurrence>, days: &[Date], zone: &TimeZone, declined: bool) -> Self {
        let mut drawn = Self { days: vec![Vec::new(); days.len()], places: vec![None; days.len()], ..Self::default() };
        let mut first_days = Vec::with_capacity(occurrences.len());
        for occurrence in occurrences {
            let on = page_days(days, days_of(&occurrence.time, zone));
            if let Kind::WorkingLocation(place) = &occurrence.event.kind {
                on.for_each(|day| drawn.places[day] = Some(place.clone()));
            } else if !on.is_empty() && is_event(&occurrence, declined) {
                let event = drawn.events.len();
                first_days.push((on.start, event));
                on.for_each(|day| drawn.days[day].push(event));
                if is_spanning(&occurrence.time, zone) {
                    drawn.spanning.push(event);
                }
                drawn.events.push(occurrence);
            }
        }
        first_days.sort_unstable();
        drawn.order = first_days.into_iter().map(|(_, event)| drawn.events[event].id()).collect();
        drawn
    }

    /// The occurrence `id` of the page's, if it is drawn as an event.
    pub(crate) fn find(&self, id: &EventId) -> Option<&Occurrence> {
        self.events.iter().find(|occurrence| occurrence.is(id))
    }

    /// The events drawn as bars across the days.
    pub(crate) fn spanning(&self) -> impl Iterator<Item = &Occurrence> {
        self.spanning.iter().map(|&event| &self.events[event])
    }

    /// The events on the day at `place` on the page, in the order it lists them.
    pub(crate) fn of_day(&self, place: usize) -> impl ExactSizeIterator<Item = &Occurrence> {
        self.days[place].iter().map(|&event| &self.events[event])
    }

    /// The event `steps` on (back, when negative) from `picked` among those the page `shows`, in
    /// the order the keyboard goes through them: with none of them picked, the first, or the last
    /// going back. None past either end.
    pub(crate) fn step_from(
        &self,
        picked: Option<&EventId>,
        steps: isize,
        shows: impl Fn(&EventId) -> bool,
    ) -> Option<&EventId> {
        let picked = picked.filter(|id| shows(id)).and_then(|id| self.order.iter().position(|event| event == id));
        let (before, after) = match picked {
            Some(at) => (&self.order[..at], &self.order[at + 1..]),
            None => (&self.order[..], &self.order[..]),
        };
        let nth = steps.unsigned_abs().saturating_sub(1);
        match steps < 0 {
            true => before.iter().rev().filter(|id| shows(id)).nth(nth),
            false => after.iter().filter(|id| shows(id)).nth(nth),
        }
    }
}

/// Whether `occurrence` is drawn as an event: not where the person works, which the day and week
/// write under the date, and not one they declined while they hide those (`declined` false).
pub(crate) fn is_event(occurrence: &Occurrence, declined: bool) -> bool {
    let works = matches!(occurrence.event.kind, Kind::WorkingLocation(_));
    !works && (declined || Answer::of(&occurrence.event) != Answer::Declined)
}

/// The places on the page of the days from `first` to `last`: none of those left off it, as a
/// week's weekends can be.
fn page_days(days: &[Date], (first, last): (Date, Date)) -> std::ops::Range<usize> {
    days.partition_point(|day| *day < first)..days.partition_point(|day| *day <= last)
}

#[cfg(test)]
mod tests;
