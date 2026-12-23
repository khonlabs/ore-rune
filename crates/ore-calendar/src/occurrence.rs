//! The times events happen in a stretch of time: each single event once, and each instance of a
//! series, whether its rule makes it or it was changed on its own.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};

use crate::calendar::CalendarId;
use crate::event::{Event, EventId, Response, Series, Status};
use crate::time::{EventTime, InstanceStart, Window};

/// One time an event happens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Occurrence {
    /// The row it comes from: the single event, the series, or the instance's own row. Shared, as
    /// a year of a daily series is hundreds of occurrences of one row.
    pub event: Arc<Event>,
    /// When this occurrence happens.
    pub time: EventTime,
    /// Where the series put it; None for a single event.
    pub instance: Option<InstanceStart>,
    /// Its copies on the other calendars shown: one invitation seen from two accounts.
    pub also_on: Vec<Arc<Event>>,
}

impl Occurrence {
    pub fn new(event: Arc<Event>, time: EventTime, instance: Option<InstanceStart>) -> Self {
        Self { event, time, instance, also_on: Vec::new() }
    }

    /// Which event this is, the same when the person changes one instance of a series and it gets
    /// a row of its own.
    pub fn id(&self) -> EventId {
        let event = self.event.series_remote().unwrap_or(&self.event.remote).to_owned();
        EventId { calendar: self.event.calendar, event, instance: self.instance }
    }

    /// Whether this is event `id`: [`Occurrence::id`] compared without making it.
    pub fn is(&self, id: &EventId) -> bool {
        let event = self.event.series_remote().unwrap_or(&self.event.remote);
        self.event.calendar == id.calendar && self.instance == id.instance && event == id.event
    }

    pub fn is_recurring(&self) -> bool {
        self.instance.is_some()
    }

    /// Every copy of it on the calendars shown, the one it is shown as first.
    pub fn copies(&self) -> impl Iterator<Item = &Event> {
        std::iter::once(&self.event).chain(&self.also_on).map(|copy| &**copy)
    }

    /// Where its calendar puts it in a day: all-day or not, its start and its length.
    fn bounds(&self, display: &TimeZone) -> Bounds {
        Bounds::of(&self.time, display)
    }
}

/// An occurrence's place in time, worked out once for sorting.
#[derive(Clone, Copy)]
struct Bounds {
    all_day: bool,
    start: Timestamp,
    length: SignedDuration,
}

impl Bounds {
    fn of(time: &EventTime, display: &TimeZone) -> Self {
        let window = time.window(display);
        Self { all_day: time.is_all_day(), start: window.start, length: window.duration() }
    }
}

/// The occurrences of `events` that happen in `window`, in the order a day shows them: all-day
/// first, then by start, longer before shorter, then by title.
///
/// `events` are single events, series and their changed instances, as the store reads them for the
/// window: an instance changed on its own takes the place of the one its series would make,
/// wherever it moved to. All-day events' days are read in `display`, the person's zone; a timed
/// series without a zone of its own counts in `series_zone`'s (its calendar's), else in `display`.
pub fn occurrences(
    events: &[Arc<Event>],
    window: Window,
    display: &TimeZone,
    series_zone: impl Fn(&Event) -> Option<TimeZone>,
) -> Vec<Occurrence> {
    let changed: HashSet<(CalendarId, &str, InstanceStart)> = events
        .iter()
        .filter_map(|event| match &event.series {
            Series::Instance { series, start } => Some((event.calendar, series.as_str(), *start)),
            Series::Single | Series::Recurring(_) => None,
        })
        .collect();
    let mut found: Vec<(Occurrence, Bounds)> = Vec::new();
    for event in events.iter().filter(|event| event.status != Status::Cancelled) {
        let Series::Recurring(recurrence) = &event.series else {
            let bounds = Bounds::of(&event.time, display);
            if happens_in(bounds, window) {
                let instance = event.series.instance_start();
                found.push((Occurrence::new(Arc::clone(event), event.time.clone(), instance), bounds));
            }
            continue;
        };
        let zone = event.time.zone().or_else(|| series_zone(event)).unwrap_or_else(|| display.clone());
        let length = event.time.window(&zone).duration();
        for start in recurrence.starts(event.time.instance_start(), &zone, length, window) {
            if changed.contains(&(event.calendar, event.remote.as_str(), start)) {
                continue;
            }
            let time = event.time.moved_to(start, &zone);
            let bounds = Bounds::of(&time, display);
            if happens_in(bounds, window) {
                found.push((Occurrence::new(Arc::clone(event), time, Some(start)), bounds));
            }
        }
    }
    found.sort_by(|(a, a_bounds), (b, b_bounds)| day_order((a, *a_bounds), (b, *b_bounds)));
    found.into_iter().map(|(occurrence, _)| occurrence).collect()
}

/// The first of `event`'s occurrences in `window`, or with `latest` the last, found without
/// placing and ordering them all: a search lists a series by one. An instance for which `own_row`
/// is true has a row of its own, which stands for it wherever it moved, and is passed over. None
/// when none happens there.
pub fn first_in(
    event: &Arc<Event>,
    window: Window,
    latest: bool,
    display: &TimeZone,
    series_zone: impl Fn(&Event) -> Option<TimeZone>,
    own_row: impl Fn(InstanceStart) -> bool,
) -> Option<Occurrence> {
    if event.status == Status::Cancelled {
        return None;
    }
    let Series::Recurring(recurrence) = &event.series else {
        let happens = happens_in(Bounds::of(&event.time, display), window);
        return happens.then(|| Occurrence::new(Arc::clone(event), event.time.clone(), event.series.instance_start()));
    };
    let zone = event.time.zone().or_else(|| series_zone(event)).unwrap_or_else(|| display.clone());
    let length = event.time.window(&zone).duration();
    let mut placed = recurrence
        .starts(event.time.instance_start(), &zone, length, window)
        .into_iter()
        .filter(|start| !own_row(*start))
        .map(|start| (start, event.time.moved_to(start, &zone)))
        .filter(|(_, time)| happens_in(Bounds::of(time, display), window));
    let found = if latest { placed.next_back() } else { placed.next() };
    found.map(|(start, time)| Occurrence::new(Arc::clone(event), time, Some(start)))
}

/// Of `occurrences`, placed for a stretch around `window`, those that happen in `window` itself,
/// in the order they came: a page read ahead of the person, narrowed to the page on screen.
pub fn within(occurrences: &[Occurrence], window: Window, display: &TimeZone) -> Vec<Occurrence> {
    occurrences.iter().filter(|occurrence| happens_in(occurrence.bounds(display), window)).cloned().collect()
}

/// One occurrence for each event seen from several shown calendars (an invitation to two of the
/// person's accounts): the organizer's copy if one is the person's, else one they haven't declined,
/// as they are going by it, else the copy on the calendar first in `order`. The others are in its
/// `also_on`.
pub fn merging_copies(occurrences: Vec<Occurrence>, order: &HashMap<CalendarId, usize>) -> Vec<Occurrence> {
    let mut first_of: HashMap<(String, InstanceStart), usize> = HashMap::new();
    let mut copies: HashMap<usize, Vec<usize>> = HashMap::new();
    for (index, occurrence) in occurrences.iter().enumerate() {
        let Some(uid) = occurrence.event.uid.as_deref().filter(|uid| !uid.is_empty()) else { continue };
        let start = occurrence.instance.unwrap_or_else(|| occurrence.time.instance_start());
        match first_of.get(&(uid.to_owned(), start)) {
            Some(&first) => copies.entry(first).or_insert_with(|| vec![first]).push(index),
            None => {
                first_of.insert((uid.to_owned(), start), index);
            }
        }
    }
    if copies.is_empty() {
        return occurrences;
    }
    let rank = |index: usize| {
        let event = &occurrences[index].event;
        let declined = event.my_response() == Some(Response::Declined);
        (!event.is_organizer(), declined, order.get(&event.calendar).copied().unwrap_or(usize::MAX), index)
    };
    let mut kept_at: HashMap<usize, Vec<Arc<Event>>> = HashMap::new();
    let mut dropped: HashSet<usize> = HashSet::new();
    for indices in copies.into_values() {
        let Some(&keep) = indices.iter().min_by_key(|&&index| rank(index)) else { continue };
        let others: Vec<usize> = indices.into_iter().filter(|&index| index != keep).collect();
        kept_at.insert(keep, others.iter().map(|&index| Arc::clone(&occurrences[index].event)).collect());
        dropped.extend(others);
    }
    occurrences
        .into_iter()
        .enumerate()
        .filter(|(index, _)| !dropped.contains(index))
        .map(|(index, mut occurrence)| {
            if let Some(also_on) = kept_at.remove(&index) {
                occurrence.also_on = also_on;
            }
            occurrence
        })
        .collect()
}

/// Whether something with `bounds` happens in `window`: one with no length happens at its start.
fn happens_in(bounds: Bounds, window: Window) -> bool {
    window.touches(bounds.start, bounds.start.saturating_add(bounds.length).unwrap_or(bounds.start))
}

/// All-day first, then by start, longer before shorter, then by title without case, then by id.
fn day_order((a, a_bounds): (&Occurrence, Bounds), (b, b_bounds): (&Occurrence, Bounds)) -> Ordering {
    b_bounds
        .all_day
        .cmp(&a_bounds.all_day)
        .then(a_bounds.start.cmp(&b_bounds.start))
        .then(b_bounds.length.cmp(&a_bounds.length))
        .then_with(|| a.event.title.to_lowercase().cmp(&b.event.title.to_lowercase()))
        .then_with(|| a.event.remote.cmp(&b.event.remote))
}

#[cfg(test)]
mod tests;
