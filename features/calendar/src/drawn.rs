//! A page's events sorted out once, as its views draw them: bars across the days for all-day
//! events and long ones, each day's timed events, and where the person works each day, which the
//! day and week views write under the date rather than draw as an event.

use jiff::civil::Date;
use jiff::tz::TimeZone;
use ore_calendar::event::{Kind, WorkPlace};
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
}

impl Drawn {
    /// `occurrences` sorted out for the page of `days` (in order), read in `zone`. Declined events
    /// stay only while the person shows them.
    pub(crate) fn new(occurrences: &[Occurrence], days: &[Date], zone: &TimeZone, declined: bool) -> Self {
        let mut drawn =
            Self { spanning: Vec::new(), timed: vec![Vec::new(); days.len()], places: vec![None; days.len()] };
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
