//! What the services hold, as it reaches the store: an account's calendar list, and pages of a
//! calendar's events. A service's copy always takes the place of the one here, but for an older
//! copy (from a search, or a read of a stretch of time) arriving after a newer one; the changes on
//! their way stay shown over it.

use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;

use jiff::Timestamp;
use ore_core::AccountId;

use super::{CalendarStore, Listed};
use crate::calendar::{Calendar, CalendarId};
use crate::event::{Event, EventId, Series, Status};
use crate::request::{RequestId, Work};

/// How far a calendar's events have been read from its service.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Listing {
    /// Not at all: nothing of it is here yet.
    #[default]
    Unread,
    /// The weeks around the day it was first looked at; not yet the rest.
    Glimpsed,
    /// Every event from a year back on; what changed since is read from `token`.
    Read { token: String },
    /// Being read whole from `since` on, after a first look at its weeks or its token having run
    /// out: an event of that stretch its service doesn't list again by the end is gone.
    Rereading { since: Timestamp },
}

/// An account's calendar list as its service gave it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CalendarList {
    /// The calendars listed, matched to the ones here by their service's id; each one's `id` is
    /// the store's to give, so what it holds is passed over.
    pub calendars: Vec<Calendar>,
    /// Calendars the service says left the list, by its ids for them.
    pub removed: Vec<String>,
    /// The list is whole: a calendar here that isn't in it left it.
    pub complete: bool,
    /// Where the next read of the list starts.
    pub token: Option<String>,
}

/// A page of a calendar's events as its service gave them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EventPage {
    pub calendar: CalendarId,
    pub events: Vec<Event>,
    /// Rows the service deleted: a single event, a whole series, or one instance's own row.
    pub removed: Vec<EventId>,
    /// On the page that ends a listing, how far the calendar is read after it; None while more
    /// pages follow.
    pub listing: Option<Listing>,
}

impl CalendarStore {
    /// Takes `account`'s calendar list from its service.
    pub fn apply_calendar_list(&mut self, account: AccountId, list: CalendarList) {
        let listed: HashSet<String> = list.calendars.iter().map(|calendar| calendar.remote.clone()).collect();
        for calendar in list.calendars {
            self.take_listed(account, calendar);
        }
        let gone: Vec<CalendarId> = self
            .listed
            .values()
            .filter(|l| l.calendar.account == account)
            .filter(|l| {
                let remote = &l.calendar.remote;
                if list.complete { !listed.contains(remote) } else { list.removed.contains(remote) }
            })
            .map(|l| l.calendar.id)
            .collect();
        for id in gone {
            self.remove_calendar(id);
        }
        let token = list.token;
        self.change_account(account, |kept| kept.list_token = token);
    }

    /// Takes `calendar`, which `account`'s service just put on its list as the person asked: the
    /// store's id for it. Taking it off the list, which the person asked for before, is let go:
    /// they want it after all, and its service has it.
    pub fn take_added(&mut self, account: AccountId, calendar: Calendar) -> CalendarId {
        let id = self.take_listed(account, calendar);
        let leaving: Vec<RequestId> = self
            .requests
            .values()
            .filter(|request| request.work == Work::Unsubscribe { calendar: id })
            .map(|request| request.id)
            .collect();
        for request in leaving {
            self.drop_request(request);
        }
        id
    }

    /// Takes `calendar` as `account`'s service lists it, matched to one here by its service's id:
    /// the store's id for it.
    fn take_listed(&mut self, account: AccountId, calendar: Calendar) -> CalendarId {
        let existing =
            self.listed.values().find(|l| l.calendar.account == account && l.calendar.remote == calendar.remote);
        let (id, listing) = match existing {
            Some(existing) => (existing.calendar.id, existing.listing.clone()),
            None => {
                self.next_calendar += 1;
                (CalendarId(self.next_calendar), Listing::Unread)
            }
        };
        let calendar = Calendar { id, account, ..calendar };
        if self.listed.get(&id).is_none_or(|kept| kept.calendar != calendar) {
            self.listed.insert(id, Listed { calendar, listing });
            self.journal.calendars.insert(id);
            self.rebuild_calendar(id);
        }
        id
    }

    /// The calendars of `account` a full pass reads, in the order they show: those shown first. One
    /// not shown that was never read waits until it is: nobody sees it, and reading it is a year
    /// of its events.
    pub fn to_read(&self, account: AccountId) -> Vec<CalendarId> {
        let (shown, unseen): (Vec<&Calendar>, Vec<&Calendar>) =
            self.calendars().into_iter().filter(|calendar| calendar.account == account).partition(|c| c.is_shown());
        let read_before = unseen.into_iter().filter(|calendar| self.listing(calendar.id) != Some(&Listing::Unread));
        shown.into_iter().chain(read_before).map(|calendar| calendar.id).collect()
    }

    /// Starts reading calendar `id` whole from `since` on: after a first look at its weeks, once
    /// its token ran out, or as the try before was cut off. The rows this try lists are noted
    /// afresh, for the end of it to take out those it didn't.
    pub fn begin_rereading(&mut self, id: CalendarId, since: Timestamp) {
        let Some(listed) = self.listed.get_mut(&id) else { return };
        listed.listing = Listing::Rereading { since };
        self.relisted.insert(id, HashSet::new());
        self.journal.calendars.insert(id);
    }

    /// Takes a page of a calendar's events from its service. A page for a calendar no longer
    /// listed is passed over.
    pub fn apply_events(&mut self, page: EventPage) {
        let Some(listed) = self.listed.get(&page.calendar) else { return };
        let rereading = match listed.listing {
            Listing::Rereading { since } => Some(since),
            _ => None,
        };
        let mut changed = BTreeSet::new();
        for event in page.events.into_iter().filter(|event| event.calendar == page.calendar) {
            self.take_copy(event, &mut changed);
        }
        self.remove_copies(&page.removed, &mut changed);
        let read_through = page.listing.is_some();
        if let Some(listing) = page.listing {
            match (rereading, &listing) {
                (Some(since), Listing::Read { .. }) => self.sweep_unlisted(page.calendar, since, &mut changed),
                _ => self.sweep_unnamed(page.calendar, &mut changed),
            }
            self.prune_orphan_cancellations(page.calendar, &mut changed);
            if let Some(listed) = self.listed.get_mut(&page.calendar) {
                listed.listing = listing;
                self.journal.calendars.insert(page.calendar);
            }
        }
        let forgets = read_through && !changed.is_empty();
        self.rebuild(changed);
        if forgets {
            self.names.forget_unsaid();
        }
    }

    /// Takes a service's copy of an event, noting its family in `changed`. A single event or a
    /// series cancelled is gone, with its instances; an instance cancelled stays, to keep its
    /// series from making it.
    pub(super) fn take_copy(&mut self, mut event: Event, changed: &mut BTreeSet<EventId>) {
        let id = event.id();
        self.note_listed(&id);
        let gone = event.status == Status::Cancelled && !matches!(event.series, Series::Instance { .. });
        if gone {
            self.remove_server_family(&id, changed);
        } else if self.takes(&event) {
            self.journal.events.insert(id.clone());
            self.names.share(&mut event);
            self.server.insert(Arc::new(event));
            changed.insert(id.whole());
        }
    }

    /// Takes out the rows a service deleted: a single event or a series with its instances, or one
    /// instance's own row. An instance its series no longer makes, as the series moved, goes named by
    /// its service's own id for it alone, which no longer says whose it was.
    pub(super) fn remove_copies(&mut self, removed: &[EventId], changed: &mut BTreeSet<EventId>) {
        let mut unknown: HashSet<(CalendarId, &str)> = HashSet::new();
        for id in removed {
            if id.instance.is_some() {
                self.remove_server_row(id, changed);
            } else if self.server.family(id).next().is_some() {
                self.remove_server_family(id, changed);
            } else {
                unknown.insert((id.calendar, &id.event));
            }
        }
        if unknown.is_empty() {
            return;
        }
        let instances = self.server.rows().filter(|row| row.series.instance_start().is_some());
        let named = instances.filter(|row| unknown.contains(&(row.calendar, &*row.remote)));
        let named: Vec<EventId> = named.map(|row| row.id()).collect();
        for id in named {
            self.remove_server_row(&id, changed);
        }
    }

    fn remove_server_row(&mut self, id: &EventId, changed: &mut BTreeSet<EventId>) {
        if self.server.remove(id).is_some() {
            self.journal.events.insert(id.clone());
            changed.insert(id.whole());
        }
    }

    /// Whether the service's copy `event` takes the place of the one here: not when it is the
    /// same, nor when it is older.
    fn takes(&self, event: &Event) -> bool {
        let Some(kept) = self.server.get(&event.id()) else { return true };
        let same = kept.etag.is_some() && kept.etag == event.etag && **kept == *event;
        let older = matches!((event.updated, kept.updated), (Some(incoming), Some(kept)) if incoming < kept);
        !same && !older
    }

    /// Notes `id` as a row its service holds now, for a reading of its calendar under way: its end
    /// keeps the row, whether a page listed it or it was made or changed here meanwhile.
    pub(super) fn note_listed(&mut self, id: &EventId) {
        if let Some(relisted) = self.relisted.get_mut(&id.calendar) {
            relisted.insert(id.clone());
        }
    }

    fn remove_server_family(&mut self, id: &EventId, changed: &mut BTreeSet<EventId>) {
        let whole = id.whole();
        for row in self.server.take_family(&whole) {
            self.journal.events.insert(row.id());
        }
        changed.insert(whole);
    }

    /// After calendar `id` was read again whole from `since` on, takes out the rows its service
    /// didn't list again, but for those over before `since`, which the reading didn't reach. With
    /// no note of what the reading listed (it began before Ore last opened), nothing is taken out.
    fn sweep_unlisted(&mut self, id: CalendarId, since: Timestamp, changed: &mut BTreeSet<EventId>) {
        let Some(relisted) = self.relisted.remove(&id) else { return };
        let unlisted: Vec<EventId> = self
            .server
            .rows_of(id)
            .filter(|row| !relisted.contains(&row.id()))
            .filter(|row| !self.over_before(row, since))
            .map(|row| row.id())
            .collect();
        for row in unlisted {
            self.server.remove(&row);
            self.journal.events.insert(row.clone());
            changed.insert(row.whole());
        }
    }

    /// Whether `row` happens wholly before `since`: a series, its last instance.
    fn over_before(&self, row: &Event, since: Timestamp) -> bool {
        let zone = self.series_zone(row);
        let window = row.time.window(&zone);
        match &row.series {
            Series::Recurring(recurrence) => recurrence
                .last_start(row.time.instance_start(), &zone)
                .and_then(|last| last.saturating_add(window.duration()).ok())
                .is_some_and(|end| end < since),
            Series::Single | Series::Instance { .. } => window.end < since,
        }
    }

    /// Now that its service has said all that changed on calendar `id`, takes out the rows of
    /// instances it gave no name: changed, deleted or moved in here, each would have been among them
    /// were it still one its series makes.
    fn sweep_unnamed(&mut self, id: CalendarId, changed: &mut BTreeSet<EventId>) {
        let unnamed = self.server.rows_of(id).filter(|row| row.remote.is_empty());
        let unnamed: Vec<EventId> = unnamed.map(|row| row.id()).collect();
        for row in unnamed {
            self.remove_server_row(&row, changed);
        }
    }

    /// Takes out the instances of calendar `id` deleted on their own whose series isn't here: they
    /// only kept a series from making them.
    fn prune_orphan_cancellations(&mut self, id: CalendarId, changed: &mut BTreeSet<EventId>) {
        let is_deleted = |row: &&Arc<Event>| row.series.instance_start().is_some() && row.status == Status::Cancelled;
        let deleted = self.server.rows_of(id).filter(is_deleted);
        let mut families: Vec<EventId> = deleted.map(|row| row.id().whole()).collect();
        families.dedup();
        for whole in families {
            if self.server.family(&whole).all(|row| is_deleted(&row)) {
                self.remove_server_family(&whole, changed);
            }
        }
    }
}
