//! Event rows by family: a single event alone, or a series with the instances changed on their
//! own, all under the series' id ([`EventId::whole`]). Families are what changes together: a
//! series deleted takes its instances with it, a series moved moves them too.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use crate::calendar::CalendarId;
use crate::event::{Event, EventId, Status};

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Families {
    rows: HashMap<EventId, Arc<Event>>,
    /// Each family's rows, under the family's id.
    members: HashMap<EventId, BTreeSet<EventId>>,
}

impl Families {
    pub fn get(&self, id: &EventId) -> Option<&Arc<Event>> {
        self.rows.get(id)
    }

    pub fn rows(&self) -> impl Iterator<Item = &Arc<Event>> {
        self.rows.values()
    }

    /// Keeps `row` under its id, in place of the row there; gives back the row it replaced.
    pub fn insert(&mut self, row: Arc<Event>) -> Option<Arc<Event>> {
        let id = row.id();
        self.members.entry(id.whole()).or_default().insert(id.clone());
        self.rows.insert(id, row)
    }

    pub fn remove(&mut self, id: &EventId) -> Option<Arc<Event>> {
        let row = self.rows.remove(id)?;
        let whole = id.whole();
        if let Some(members) = self.members.get_mut(&whole) {
            members.remove(id);
            if members.is_empty() {
                self.members.remove(&whole);
            }
        }
        Some(row)
    }

    /// The rows of the family `whole`: the event or series first, then its instances in order.
    pub fn family(&self, whole: &EventId) -> impl Iterator<Item = &Arc<Event>> {
        self.members.get(whole).into_iter().flatten().filter_map(|id| self.rows.get(id))
    }

    /// Takes the family `whole` out, every row of it.
    pub fn take_family(&mut self, whole: &EventId) -> Vec<Arc<Event>> {
        let ids = self.members.remove(whole).unwrap_or_default();
        ids.iter().filter_map(|id| self.rows.remove(id)).collect()
    }

    /// Takes out every family whose single event or series is cancelled: deleted, with its
    /// instances. An instance cancelled on its own stays, to keep its series from making it.
    pub fn drop_deleted(&mut self) {
        let deleted: Vec<EventId> = self
            .rows
            .values()
            .filter(|row| row.status == Status::Cancelled && row.series.instance_start().is_none())
            .map(|row| row.id())
            .collect();
        for whole in deleted {
            self.take_family(&whole);
        }
    }

    /// The families of `calendar`, by their ids.
    pub fn families_of(&self, calendar: CalendarId) -> Vec<EventId> {
        self.members.keys().filter(|whole| whole.calendar == calendar).cloned().collect()
    }
}
