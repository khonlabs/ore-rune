//! What changed in the store since it was last asked, for whatever keeps a copy of it (the
//! database) to change the same way, and the store read back from that copy. Only what can't be
//! worked out again is kept: the services' copies, how far each calendar is read, and the changes
//! on their way. What is shown follows from those.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use ore_core::AccountId;

use super::{CalendarAccount, CalendarStore, Listed};
use crate::calendar::CalendarId;
use crate::event::{Event, EventId};
use crate::request::{Request, RequestId};

/// Which records changed since the changes were last taken.
#[derive(Clone, Debug, Default)]
pub(super) struct Journal {
    pub accounts: BTreeSet<AccountId>,
    pub calendars: BTreeSet<CalendarId>,
    pub events: BTreeSet<EventId>,
    pub requests: BTreeSet<RequestId>,
}

/// The store's changes, each record as it now stands, None for one gone. A calendar gone takes
/// its events and the changes on their way to it with it; an account gone, its calendars.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CalendarChanges {
    pub accounts: Vec<(AccountId, Option<CalendarAccount>)>,
    pub calendars: Vec<(CalendarId, Option<Listed>)>,
    /// Event rows as their services last gave them.
    pub events: Vec<(EventId, Option<Arc<Event>>)>,
    pub requests: Vec<(RequestId, Option<Request>)>,
}

impl CalendarChanges {
    pub fn is_empty(&self) -> bool {
        self.accounts.is_empty() && self.calendars.is_empty() && self.events.is_empty() && self.requests.is_empty()
    }

    /// These changes followed by `later`: where both name a record, `later`'s stands. What a copy
    /// that missed some changes (a write that failed) needs to catch up. Each record as it last
    /// stood is as the store had it, so the copy comes out as the store is.
    pub fn merge(&mut self, later: CalendarChanges) {
        merge_records(&mut self.accounts, later.accounts);
        merge_records(&mut self.calendars, later.calendars);
        merge_records(&mut self.events, later.events);
        merge_records(&mut self.requests, later.requests);
    }
}

/// `records` followed by `later`, each record once, as `later` has it where it has it.
fn merge_records<K: Ord, R>(records: &mut Vec<(K, R)>, later: Vec<(K, R)>) {
    let mut merged: BTreeMap<K, R> = std::mem::take(records).into_iter().collect();
    merged.extend(later);
    *records = merged.into_iter().collect();
}

/// A store as it was kept.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SavedCalendars {
    pub accounts: Vec<(AccountId, CalendarAccount)>,
    pub calendars: Vec<Listed>,
    pub events: Vec<Event>,
    pub requests: Vec<Request>,
}

impl CalendarStore {
    /// The store as it was kept. A request on its way when Ore closed is asked again; an event or
    /// a request of a calendar no longer kept is left out.
    pub fn load(saved: SavedCalendars) -> Self {
        let mut store = Self::new();
        store.accounts = saved.accounts.into_iter().collect();
        for listed in saved.calendars {
            store.next_calendar = store.next_calendar.max(listed.calendar.id.0);
            store.listed.insert(listed.calendar.id, listed);
        }
        for mut event in saved.events.into_iter().filter(|event| store.listed.contains_key(&event.calendar)) {
            store.names.share(&mut event);
            store.server.insert(Arc::new(event));
        }
        for request in saved.requests.into_iter().filter(|request| store.listed.contains_key(&request.work.calendar()))
        {
            store.next_request = store.next_request.max(request.id.0);
            store.requests.insert(request.id, Request { stage: request.stage.clone().reopened(), ..request });
        }
        let calendars: Vec<CalendarId> = store.listed.keys().copied().collect();
        for id in calendars {
            store.rebuild_calendar(id);
        }
        let families: Vec<EventId> = store.server.rows().map(|row| row.id()).collect();
        let changed = families.into_iter().chain(store.requests.values().flat_map(|request| request.work.events()));
        let changed: Vec<EventId> = changed.collect();
        store.rebuild(changed);
        store
    }

    /// What changed since this was last asked, each record as it now stands.
    pub fn take_changes(&mut self) -> CalendarChanges {
        let journal = std::mem::take(&mut self.journal);
        CalendarChanges {
            accounts: journal.accounts.into_iter().map(|id| (id, self.accounts.get(&id).cloned())).collect(),
            calendars: journal.calendars.into_iter().map(|id| (id, self.listed.get(&id).cloned())).collect(),
            events: journal
                .events
                .into_iter()
                .map(|id| {
                    let row = self.server.get(&id).cloned();
                    (id, row)
                })
                .collect(),
            requests: journal.requests.into_iter().map(|id| (id, self.requests.get(&id).cloned())).collect(),
        }
    }
}
