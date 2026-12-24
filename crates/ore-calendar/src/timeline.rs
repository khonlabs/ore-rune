//! Events in order of time, so that what a page asks for, the days it shows, costs what happens
//! around them and not every event there is, however full the years either side. What happens once
//! is kept by when it starts; a series is kept read, ready to say where its instances are in any
//! stretch of time.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};

use crate::calendar::CalendarId;
use crate::event::{Event, EventId, Series, Status};
use crate::occurrence::{Occurrence, happens_in, in_day_order};
use crate::recurrence::Instances;
use crate::time::{InstanceStart, Window};

#[cfg(test)]
mod tests;

/// How long an event may last and still be found by when it starts: as far before a page as it
/// looks for what is still on. The few that last longer are looked at for every page.
const BRIEF: SignedDuration = SignedDuration::from_hours(7 * 24);

/// Room either side of a stretch of time for whole days, kept by when they start in UTC and read
/// in the person's zone.
const TO_SPARE: SignedDuration = SignedDuration::from_hours(24);

/// How far a series is looked through at first for the instance nearest a moment, twice as far each
/// time it has none there.
const NEARBY: SignedDuration = SignedDuration::from_hours(4 * 7 * 24);

/// Single events, series and their changed instances, in order of time.
#[derive(Clone, Debug, Default)]
pub struct Timeline {
    /// What happens once and is over within [`BRIEF`], by when it starts.
    brief: BTreeMap<Timestamp, Vec<Arc<Event>>>,
    /// What happens once and lasts longer.
    lasting: Vec<Arc<Event>>,
    series: HashMap<EventId, Arc<Repeating>>,
}

impl Timeline {
    /// `events`, in any order, as [`insert`](Self::insert) takes in each one's family.
    pub fn of(events: &[Arc<Event>], series_zone: impl Fn(&Event) -> TimeZone) -> Self {
        let mut families: HashMap<EventId, Vec<Arc<Event>>> = HashMap::new();
        for event in events {
            families.entry(event.id().whole()).or_default().push(Arc::clone(event));
        }
        let mut timeline = Self::default();
        for family in families.values() {
            timeline.insert(family, &series_zone);
        }
        timeline
    }

    /// Takes in `family`, a single event alone, or a series with its changed instances: one changed
    /// on its own, or cancelled, takes the place of the one its series would make, wherever it moved
    /// to. The series counts in the zone `series_zone` gives it.
    pub fn insert(&mut self, family: &[Arc<Event>], series_zone: impl Fn(&Event) -> TimeZone) {
        for event in family.iter().filter(|event| event.status != Status::Cancelled) {
            if let Series::Recurring(recurrence) = &event.series {
                let instances = recurrence.instances(event.time.instance_start(), &series_zone(event));
                let own_rows = family.iter().filter_map(|row| row.series.instance_start()).collect();
                let series = Repeating {
                    length: event.time.window(instances.zone()).duration(),
                    event: Arc::clone(event),
                    instances,
                    own_rows,
                };
                self.series.insert(event.id(), Arc::new(series));
            } else {
                match brief_start(event) {
                    Some(start) => self.brief.entry(start).or_default().push(Arc::clone(event)),
                    None => self.lasting.push(Arc::clone(event)),
                }
            }
        }
    }

    /// Takes `family` out, as it was taken in.
    pub fn remove(&mut self, family: &[Arc<Event>]) {
        for event in family {
            let is_other = |kept: &Arc<Event>| !Arc::ptr_eq(kept, event);
            if matches!(event.series, Series::Recurring(_)) {
                self.series.remove(&event.id());
            } else if let Some(start) = brief_start(event) {
                if let Some(events) = self.brief.get_mut(&start) {
                    events.retain(is_other);
                    if events.is_empty() {
                        self.brief.remove(&start);
                    }
                }
            } else {
                self.lasting.retain(is_other);
            }
        }
    }

    /// The occurrences in `window` of the events on the calendars that `shows`, in the order a day
    /// shows them: all-day first, then by start, longer before shorter, then by title. All-day
    /// events' days are read in `display`, the person's zone.
    pub fn occurrences(
        &self,
        window: Window,
        display: &TimeZone,
        shows: impl Fn(CalendarId) -> bool,
    ) -> Vec<Occurrence> {
        let from = window.start.saturating_sub(BRIEF + TO_SPARE).unwrap_or(Timestamp::MIN);
        let to = window.end.saturating_add(TO_SPARE).unwrap_or(Timestamp::MAX);
        let near = self.brief.range(from..=to).flat_map(|(_, events)| events);
        let once = near
            .chain(&self.lasting)
            .filter(|event| shows(event.calendar) && happens_in(&event.time, window, display))
            .map(once);
        let series = self.series.values().filter(|series| shows(series.event.calendar));
        in_day_order(once.chain(series.flat_map(|series| series.occurrences(window, display))), display)
    }

    /// Every single event and changed instance, in no order.
    pub fn once(&self) -> impl Iterator<Item = &Arc<Event>> {
        self.brief.values().flatten().chain(&self.lasting)
    }

    /// Every series, in no order.
    pub fn series(&self) -> impl Iterator<Item = &Arc<Repeating>> {
        self.series.values()
    }
}

/// When `event`, which happens once, starts, as it is kept by; None when it lasts too long.
fn brief_start(event: &Event) -> Option<Timestamp> {
    let window = event.time.window(&TimeZone::UTC);
    (window.duration() <= BRIEF).then_some(window.start)
}

/// The one time `event` happens, when it is no series.
pub fn once(event: &Arc<Event>) -> Occurrence {
    Occurrence::new(Arc::clone(event), event.time.clone(), event.series.instance_start())
}

/// A series ready to say when it happens.
#[derive(Clone, Debug)]
pub struct Repeating {
    pub event: Arc<Event>,
    instances: Instances,
    /// How long each of them lasts.
    length: SignedDuration,
    /// The instances with a row of their own, which stands for them.
    own_rows: HashSet<InstanceStart>,
}

impl Repeating {
    /// Its occurrences in `window`, in order. All-day ones' days are read in `display`.
    pub fn occurrences(&self, window: Window, display: &TimeZone) -> impl DoubleEndedIterator<Item = Occurrence> {
        self.instances
            .starts(self.length, window)
            .into_iter()
            .filter(|start| !self.own_rows.contains(start))
            .map(|start| (self.event.time.moved_to(start, self.instances.zone()), start))
            .filter(move |(time, _)| happens_in(time, window, display))
            .map(|(time, start)| Occurrence::new(Arc::clone(&self.event), time, Some(start)))
    }

    /// Its first occurrence in `window`, looked for from the start on.
    pub fn first_in(&self, window: Window, display: &TimeZone) -> Option<Occurrence> {
        let mut from = window.start.max(self.event.time.window(display).start);
        let mut reach = NEARBY;
        while from < window.end {
            let to = from.saturating_add(reach).unwrap_or(Timestamp::MAX).min(window.end);
            let first = self.occurrences(Window::new(from, to), display).next();
            if first.is_some() {
                return first;
            }
            (from, reach) = (to, reach.saturating_mul(2));
        }
        None
    }

    /// Its last occurrence in `window`, looked for from the end back.
    pub fn last_in(&self, window: Window, display: &TimeZone) -> Option<Occurrence> {
        let mut to = window.end;
        let mut reach = NEARBY;
        while window.start < to {
            let back = to.saturating_sub(reach).unwrap_or(Timestamp::MIN).max(window.start);
            let last = self.occurrences(Window::new(back, to), display).next_back();
            if last.is_some() {
                return last;
            }
            (to, reach) = (back, reach.saturating_mul(2));
        }
        None
    }
}
