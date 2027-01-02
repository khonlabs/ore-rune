//! The times events happen in a stretch of time: each single event once, and each instance of a
//! series, whether its rule makes it or it was changed on its own.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::calendar::CalendarId;
use crate::event::{Event, EventId, Response};
use crate::time::{EventTime, InstanceStart, Window};
use crate::timeline::Timeline;

/// One time an event happens.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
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
        EventId { instance: self.instance, ..self.event.id() }
    }

    /// Whether this is event `id`: [`Occurrence::id`] compared without making it.
    pub fn is(&self, id: &EventId) -> bool {
        self.event.calendar == id.calendar && self.instance == id.instance && *self.remote() == *id.event
    }

    /// Whether it is over by `at`, its days read in `zone`.
    pub fn has_ended(&self, at: Timestamp, zone: &TimeZone) -> bool {
        self.time.window(zone).end <= at
    }

    /// What its service knows the event by, or the series it is of.
    pub(crate) fn remote(&self) -> &str {
        self.event.series_remote().unwrap_or(&self.event.remote)
    }

    /// Every copy of it on the calendars shown, the one it is shown as first.
    pub fn copies(&self) -> impl Iterator<Item = &Event> {
        std::iter::once(&self.event).chain(&self.also_on).map(|copy| &**copy)
    }
}

/// The occurrences of `events` in `window`, as [`Timeline::occurrences`] orders them, for events
/// asked about this once. All-day events' days are read in `display`, the person's zone; a timed
/// series without a zone of its own counts in `series_zone`'s (its calendar's), else in `display`.
pub fn occurrences(
    events: &[Arc<Event>],
    window: Window,
    display: &TimeZone,
    series_zone: impl Fn(&Event) -> Option<TimeZone>,
) -> Vec<Occurrence> {
    let zone = |event: &Event| event.time.zone().or_else(|| series_zone(event)).unwrap_or_else(|| display.clone());
    Timeline::of(events, zone).occurrences(window, display, |_| true)
}

/// `occurrences` in the order a day shows them, whole days read in `display`: all-day first, then
/// by start, longer before shorter, then by title without case, then by id.
pub(crate) fn in_day_order(occurrences: impl Iterator<Item = Occurrence>, display: &TimeZone) -> Vec<Occurrence> {
    let mut placed: Vec<(Occurrence, Window)> = occurrences
        .map(|occurrence| {
            let window = occurrence.time.window(display);
            (occurrence, window)
        })
        .collect();
    placed.sort_by(|(a, a_window), (b, b_window)| {
        let all_day_first = b.time.is_all_day().cmp(&a.time.is_all_day());
        all_day_first
            .then(a_window.start.cmp(&b_window.start))
            .then(b_window.end.cmp(&a_window.end))
            .then_with(|| a.event.title.to_lowercase().cmp(&b.event.title.to_lowercase()))
            .then_with(|| (&a.event.remote, a.event.calendar).cmp(&(&b.event.remote, b.event.calendar)))
    });
    placed.into_iter().map(|(occurrence, _)| occurrence).collect()
}

/// Whether something at `time`, whole days read in `display`, happens in `window`: one with no
/// length happens at its start.
pub(crate) fn happens_in(time: &EventTime, window: Window, display: &TimeZone) -> bool {
    let Window { start, end } = time.window(display);
    window.touches(start, end)
}

/// One occurrence for each event seen from several shown calendars (an invitation to two of the
/// person's accounts): the organizer's copy if one is the person's, else one they haven't declined,
/// as they are going by it, else the copy on the calendar first in `order`. The others are in its
/// `also_on`.
pub fn merging_copies(occurrences: Vec<Occurrence>, order: &HashMap<CalendarId, usize>) -> Vec<Occurrence> {
    let mut copies: HashMap<(&str, InstanceStart), Vec<usize>> = HashMap::new();
    for (index, occurrence) in occurrences.iter().enumerate() {
        if let Some(uid) = occurrence.event.uid.as_deref().filter(|uid| !uid.is_empty()) {
            let start = occurrence.instance.unwrap_or_else(|| occurrence.time.instance_start());
            copies.entry((uid, start)).or_default().push(index);
        }
    }
    let rank = |index: usize| {
        let event = &occurrences[index].event;
        let declined = event.my_response() == Some(Response::Declined);
        (!event.is_organizer(), declined, order.get(&event.calendar).copied().unwrap_or(usize::MAX), index)
    };
    let mut also_on: HashMap<usize, Vec<Arc<Event>>> = HashMap::new();
    let mut dropped: HashSet<usize> = HashSet::new();
    for indices in copies.into_values().filter(|indices| indices.len() > 1) {
        let Some(&keep) = indices.iter().min_by_key(|&&index| rank(index)) else { continue };
        let others: Vec<usize> = indices.into_iter().filter(|&index| index != keep).collect();
        also_on.insert(keep, others.iter().map(|&index| Arc::clone(&occurrences[index].event)).collect());
        dropped.extend(others);
    }
    occurrences
        .into_iter()
        .enumerate()
        .filter(|(index, _)| !dropped.contains(index))
        .map(|(index, mut occurrence)| {
            occurrence.also_on = also_on.remove(&index).unwrap_or_default();
            occurrence
        })
        .collect()
}

#[cfg(test)]
mod tests;
