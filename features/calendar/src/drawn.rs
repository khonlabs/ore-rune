//! A page's events sorted out once, as its views draw them: bars across the days for all-day
//! events and long ones, each day's timed events, where the person works each day, which the day
//! and week views write under the date rather than draw as an event, and how much of each day
//! events take, which the year shades its days by. The keyboard goes through the events in the
//! order the days list them.

use std::collections::{BTreeMap, HashSet};

use jiff::civil::Date;
use jiff::tz::TimeZone;
use ore_calendar::busy::busy_minutes;
use ore_calendar::event::{EventId, Kind, WorkPlace};
use ore_calendar::layout::{days_of, is_spanning};
use ore_calendar::occurrence::Occurrence;

use crate::look::Answer;

/// The events of a page, sorted out for drawing.
#[derive(Clone, Debug, Default)]
pub(crate) struct Drawn {
    /// All-day events, and timed ones a day or longer: bars across the days they span.
    pub spanning: Vec<Occurrence>,
    /// Each day's timed events, by the day's place on the page: one past midnight is on both
    /// days it reaches.
    pub timed: Vec<Vec<Occurrence>>,
    /// Where the person works each day, by the day's place on the page.
    pub places: Vec<Option<WorkPlace>>,
    /// The minutes events take on each day with any taken ([`busy_minutes`]).
    pub busy: BTreeMap<Date, u32>,
}

impl Drawn {
    /// `occurrences` sorted out for the page of `days` (in order), read in `zone`. Declined events
    /// stay only while the person shows them.
    pub(crate) fn new(occurrences: &[Occurrence], days: &[Date], zone: &TimeZone, declined: bool) -> Self {
        let busy = match (days.first(), days.last()) {
            (Some(&first), Some(&last)) => busy_minutes(occurrences, first, last, zone),
            _ => BTreeMap::new(),
        };
        let mut drawn =
            Self { spanning: Vec::new(), timed: vec![Vec::new(); days.len()], places: vec![None; days.len()], busy };
        for occurrence in occurrences {
            let on = page_days(days, days_of(&occurrence.time, zone));
            match &occurrence.event.kind {
                Kind::WorkingLocation(place) => on.for_each(|day| drawn.places[day] = Some(place.clone())),
                _ if !is_event(occurrence, declined) => {}
                _ if is_spanning(&occurrence.time, zone) => drawn.spanning.push(occurrence.clone()),
                _ => on.for_each(|day| drawn.timed[day].push(occurrence.clone())),
            }
        }
        drawn
    }

    /// The occurrence `id` of the page's, if it is drawn as an event.
    pub(crate) fn find(&self, id: &EventId) -> Option<&Occurrence> {
        self.spanning.iter().chain(self.timed.iter().flatten()).find(|occurrence| occurrence.is(id))
    }

    /// The events on `day`, the day at `place` on the page, in the order a day lists them: all-day
    /// first, then by start, longer before shorter.
    pub(crate) fn of_day(&self, place: usize, day: Date, zone: &TimeZone) -> Vec<&Occurrence> {
        let spanning = self.spanning.iter().filter(|occurrence| {
            let (first, last) = days_of(&occurrence.time, zone);
            (first..=last).contains(&day)
        });
        let mut events: Vec<&Occurrence> = spanning.chain(self.timed.get(place).into_iter().flatten()).collect();
        // Stable: of two starting together, the spanning one, the longer, stays first.
        events.sort_by_key(|occurrence| (!occurrence.time.is_all_day(), occurrence.time.window(zone).start));
        events
    }

    /// The event `steps` on (back, when negative) from `picked` among the page's that `shown` says
    /// were drawn, in the order the keyboard goes through them ([`Drawn::in_order`]): with none of
    /// them picked, the first, or the last going back. None past either end.
    pub(crate) fn step_from(
        &self,
        picked: Option<&EventId>,
        steps: isize,
        days: &[Date],
        zone: &TimeZone,
        shown: impl Fn(&EventId) -> bool,
    ) -> Option<EventId> {
        let order: Vec<EventId> = self.in_order(days, zone).into_iter().filter(|id| shown(id)).collect();
        let next = match picked.and_then(|picked| order.iter().position(|id| id == picked)) {
            Some(at) => at.checked_add_signed(steps)?,
            None if steps < 0 => order.len().checked_sub(1)?,
            None => 0,
        };
        order.into_iter().nth(next)
    }

    /// The page's events, each once, day by day of `days` as each day lists them ([`Drawn::of_day`]).
    fn in_order(&self, days: &[Date], zone: &TimeZone) -> Vec<EventId> {
        let mut seen = HashSet::new();
        let mut order = Vec::new();
        for (place, &day) in days.iter().enumerate() {
            for occurrence in self.of_day(place, day, zone) {
                let id = occurrence.id();
                if seen.insert(id.clone()) {
                    order.push(id);
                }
            }
        }
        order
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
