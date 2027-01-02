//! Event rows by family: a single event alone, or a series with the instances changed on their
//! own, all under the series' id ([`EventId::whole`]). Families are what changes together: a
//! series deleted takes its instances with it, a series moved moves them too.

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::calendar::CalendarId;
use crate::event::{Event, EventId, Status};

/// Rows by id. A series' id comes right before those of its instances, in order of time, so a
/// family is one stretch of them, and a calendar's families are another.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Families(BTreeMap<EventId, Arc<Event>>);

impl Families {
    pub fn get(&self, id: &EventId) -> Option<&Arc<Event>> {
        self.0.get(id)
    }

    pub fn rows(&self) -> impl Iterator<Item = &Arc<Event>> {
        self.0.values()
    }

    /// The rows of `calendar`, family by family.
    pub fn rows_of(&self, calendar: CalendarId) -> impl Iterator<Item = &Arc<Event>> {
        let first = EventId { calendar, event: Arc::default(), instance: None };
        self.0.range(first..).take_while(move |(id, _)| id.calendar == calendar).map(|(_, row)| row)
    }

    /// Keeps `row` under its id, in place of the row there; gives back the row it replaced.
    pub fn insert(&mut self, row: Arc<Event>) -> Option<Arc<Event>> {
        self.0.insert(row.id(), row)
    }

    pub fn remove(&mut self, id: &EventId) -> Option<Arc<Event>> {
        self.0.remove(id)
    }

    /// The rows of the family `whole`: the event or series first, then its instances in order.
    pub fn family(&self, whole: &EventId) -> impl Iterator<Item = &Arc<Event>> {
        let is_of_it = |id: &EventId| id.calendar == whole.calendar && id.event == whole.event;
        self.0.range(whole..).take_while(move |(id, _)| is_of_it(id)).map(|(_, row)| row)
    }

    /// Takes the family `whole` out, every row of it.
    pub fn take_family(&mut self, whole: &EventId) -> Vec<Arc<Event>> {
        let ids: Vec<EventId> = self.family(whole).map(|row| row.id()).collect();
        ids.iter().filter_map(|id| self.0.remove(id)).collect()
    }

    /// Takes out every family whose single event or series is cancelled: deleted, with its
    /// instances. An instance cancelled on its own stays, to keep its series from making it.
    pub fn drop_deleted(&mut self) {
        let deleted: Vec<EventId> = self
            .rows()
            .filter(|row| row.status == Status::Cancelled && row.series.instance_start().is_none())
            .map(|row| row.id())
            .collect();
        for whole in deleted {
            self.take_family(&whole);
        }
    }

    /// The families of `calendar`, by their ids.
    pub fn families_of(&self, calendar: CalendarId) -> Vec<EventId> {
        let mut families: Vec<EventId> = self.rows_of(calendar).map(|row| row.id().whole()).collect();
        families.dedup();
        families
    }
}
