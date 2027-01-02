//! Every calendar and event of every account: the only place the UI reads them from, and the only
//! thing that changes them. What each calendar's service holds reaches the store as pages
//! ([`CalendarStore::apply_calendar_list`], [`CalendarStore::apply_events`]); what changes here
//! reaches the services as requests.
//!
//! The store keeps the services' copies apart from the changes on their way to them, and shows
//! each event as its service's copy with every change still on its way made over it, in the order
//! the changes were made. So a service's copy can change underneath at any time without losing a
//! change made here; a change taken back before it was asked is dropped; and a change the service
//! refuses leaves the service's copy showing.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use jiff::tz::TimeZone;
use ore_core::AccountId;
use ore_core::people::{Met, People};

use crate::calendar::{Calendar, CalendarId, Palette, Settings};
use crate::event::{Event, EventId, Status};
use crate::occurrence::{self, Occurrence};
use crate::request::{Request, RequestId, Work};
use crate::search::Index;
use crate::time::Window;
use crate::timeline::Timeline;

mod apply;
mod families;
mod journal;
mod listing;
mod names;
mod overlay;
mod requests;
mod series;
mod standing;

#[cfg(test)]
mod tests;

pub use journal::{CalendarChanges, SavedCalendars};
pub use listing::{CalendarList, EventPage, Listing};
pub use overlay::made_over;
pub use requests::Call;

use families::Families;
use journal::Journal;
use names::Names;

/// What the store keeps of an account beside its calendars.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CalendarAccount {
    /// The colours its events and calendars can take.
    pub palette: Palette,
    pub settings: Settings,
    /// Kinds of event its service refused to make, by [`Kind::name`](crate::event::Kind::name):
    /// not offered again.
    pub unsupported: BTreeSet<String>,
    /// Where the next read of its calendar list starts; None to read the list whole.
    pub list_token: Option<String>,
}

impl CalendarAccount {
    /// Whether what is shown of it differs from `other`: all but where its list is read from next.
    fn is_shown_unlike(&self, other: &Self) -> bool {
        let Self { palette, settings, unsupported, list_token: _ } = self;
        (palette, settings, unsupported) != (&other.palette, &other.settings, &other.unsupported)
    }
}

/// A calendar as its service lists it, and how far its events have been read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub calendar: Calendar,
    pub listing: Listing,
}

#[derive(Clone, Debug, Default)]
pub struct CalendarStore {
    accounts: BTreeMap<AccountId, CalendarAccount>,
    listed: BTreeMap<CalendarId, Listed>,
    /// Calendars as shown: the services' copies with the changes on their way made over them.
    calendars: BTreeMap<CalendarId, Calendar>,
    /// Event rows as their services last gave them.
    server: Families,
    /// Event rows as shown.
    rows: Families,
    /// The same rows, those of the calendars hidden among them, in order of time.
    timeline: Timeline,
    names: Names,
    requests: BTreeMap<RequestId, Request>,
    /// For each calendar being read again whole, the rows listed again so far.
    relisted: HashMap<CalendarId, HashSet<EventId>>,
    next_calendar: u64,
    next_request: u64,
    journal: Journal,
    revision: u64,
    calendars_revision: u64,
}

impl CalendarStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Moves on with every change to what the store shows, so a view can keep what it derives
    /// until it does.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Moves on with every change to the calendars themselves, what their accounts are kept with among
    /// them, but not with one to their events: until it does, an event that is as it was shows as it
    /// did.
    pub fn calendars_revision(&self) -> u64 {
        self.calendars_revision
    }

    pub fn account(&self, account: AccountId) -> Option<&CalendarAccount> {
        self.accounts.get(&account)
    }

    /// The accounts it keeps anything of: their colours and settings, or calendars.
    pub fn accounts(&self) -> BTreeSet<AccountId> {
        let listed = self.listed.values().map(|listed| listed.calendar.account);
        self.accounts.keys().copied().chain(listed).collect()
    }

    /// Keeps the colours `account`'s service offers.
    pub fn set_palette(&mut self, account: AccountId, palette: Palette) {
        self.change_account(account, |kept| kept.palette = palette);
    }

    /// Keeps `account`'s settings as its service has them.
    pub fn set_settings(&mut self, account: AccountId, settings: Settings) {
        self.change_account(account, |kept| kept.settings = settings);
    }

    /// Forgets `account`: its calendars, their events and every change on its way to them.
    pub fn remove_account(&mut self, account: AccountId) {
        let calendars: Vec<CalendarId> =
            self.listed.values().filter(|listed| listed.calendar.account == account).map(|l| l.calendar.id).collect();
        for calendar in calendars {
            self.remove_calendar(calendar);
        }
        if self.accounts.remove(&account).is_some() {
            self.journal.accounts.insert(account);
            self.show_calendars_anew();
        }
    }

    /// The calendars shown, every account's: by account, its primary calendar first, then those
    /// it owns, then the others, each by title.
    pub fn calendars(&self) -> Vec<&Calendar> {
        let mut calendars: Vec<&Calendar> = self.calendars.values().collect();
        calendars.sort_by_cached_key(|calendar| {
            let owned = calendar.access == crate::calendar::AccessRole::Owner;
            (calendar.account, !calendar.primary, !owned, calendar.title().to_lowercase(), calendar.id)
        });
        calendars
    }

    pub fn calendar(&self, id: CalendarId) -> Option<&Calendar> {
        self.calendars.get(&id)
    }

    /// The calendars events can be added to, in [`calendars`](Self::calendars)' order: those the
    /// person can write to and keeps in their list.
    pub fn writable_calendars(&self) -> Vec<&Calendar> {
        self.calendars().into_iter().filter(|calendar| calendar.is_writable() && !calendar.hidden).collect()
    }

    /// The calendar new events go on: the first account's primary calendar, else the first one
    /// events can be added to.
    pub fn default_calendar(&self) -> Option<&Calendar> {
        let writable = self.writable_calendars();
        writable.iter().find(|calendar| calendar.primary).or(writable.first()).copied()
    }

    /// `account`'s settings, or the usual ones while its service hasn't given them.
    pub fn settings(&self, account: AccountId) -> Settings {
        self.accounts.get(&account).map(|kept| kept.settings).unwrap_or_default()
    }

    /// `account`'s calendar its service calls `remote`.
    pub fn calendar_named(&self, account: AccountId, remote: &str) -> Option<&Calendar> {
        self.calendars.values().find(|calendar| calendar.account == account && calendar.remote == remote)
    }

    /// How far calendar `id`'s events have been read.
    pub fn listing(&self, id: CalendarId) -> Option<&Listing> {
        self.listed.get(&id).map(|listed| &listed.listing)
    }

    /// The row shown under `id`: a single event, a series, or an instance with a row of its own;
    /// none for an instance deleted on its own.
    pub fn event(&self, id: &EventId) -> Option<&Arc<Event>> {
        self.row(id).filter(|row| row.status != Status::Cancelled)
    }

    /// The row shown under `id`, cancelled or not, while its calendar shows in the list.
    fn row(&self, id: &EventId) -> Option<&Arc<Event>> {
        self.rows.get(id).filter(|row| self.calendars.contains_key(&row.calendar))
    }

    /// Every row shown but those cancelled, family by family, while their calendars show in the list.
    fn shown_rows(&self) -> impl Iterator<Item = &Arc<Event>> {
        let is_listed = |row: &&Arc<Event>| self.calendars.contains_key(&row.calendar);
        self.rows.rows().filter(|row| row.status != Status::Cancelled).filter(is_listed)
    }

    /// The occurrence `id` names: a single event, or an instance of a series, whether it has a row
    /// of its own or its series makes it; none for an instance deleted on its own, or one its
    /// series doesn't make, as one cut short before it.
    pub fn occurrence(&self, id: &EventId) -> Option<Occurrence> {
        if let Some(row) = self.row(id) {
            let shown = row.status != Status::Cancelled;
            return shown.then(|| Occurrence::new(row.clone(), row.time.clone(), id.instance));
        }
        let start = id.instance?;
        let series = self.event(&id.whole())?;
        let zone = self.series_zone(series);
        series
            .makes(start, &zone)
            .then(|| Occurrence::new(series.clone(), series.time.moved_to(start, &zone), Some(start)))
    }

    /// What happens in `window` on the shown calendars, as a day shows it, copies of one event on
    /// several calendars shown once. All-day events' days are read in `display`, the person's zone.
    pub fn occurrences(&self, window: Window, display: &TimeZone) -> Vec<Occurrence> {
        occurrence::merging_copies(self.timeline.occurrences(window, display, |id| self.shows(id)), &self.order())
    }

    /// The occurrences in `window` on the person's own calendars, each account's primary one,
    /// whether it shows or not: what takes the person's time, as [`occurrences`](Self::occurrences)
    /// places them, a copy on each calendar holding one.
    pub fn own_occurrences(&self, window: Window, display: &TimeZone) -> Vec<Occurrence> {
        let is_own = |id| self.calendar(id).is_some_and(|calendar| calendar.primary);
        self.timeline.occurrences(window, display, is_own)
    }

    /// The events of the shown calendars made ready to search, as the store holds them now.
    pub fn search_index(&self) -> Index {
        Index::new(&self.timeline, |id| self.shows(id), self.order())
    }

    /// Whether the events of calendar `id` show.
    fn shows(&self, id: CalendarId) -> bool {
        self.calendar(id).is_some_and(Calendar::is_shown)
    }

    /// Each calendar's place in [`calendars`](Self::calendars): which of an event's copies stands
    /// for the others.
    fn order(&self) -> HashMap<CalendarId, usize> {
        self.calendars().into_iter().enumerate().map(|(place, calendar)| (calendar.id, place)).collect()
    }

    /// Meets everyone the person's events are with, on any calendar: each event's organizer and
    /// guests, never the person themselves nor a room. An event cancelled is with no one.
    pub fn meet_guests(&self, people: &mut People) {
        for event in self.shown_rows() {
            if let Some(organizer) = event.organizer.as_ref().filter(|organizer| !organizer.is_self)
                && let Some(email) = &organizer.email
            {
                people.meet(organizer.name.as_deref().unwrap_or_default(), email, Met::OnEvent);
            }
            for guest in event.attendees.iter().filter(|guest| !guest.is_self && !guest.resource) {
                people.meet(guest.name.as_deref().unwrap_or_default(), &guest.email, Met::OnEvent);
            }
        }
    }

    /// Every copy shown of the event with this UID, on any calendar: how an invitation in mail
    /// finds the event it is about. Looked for among them all, as only the few invitations at hand ask,
    /// each once every time anything here changes.
    pub fn copies<'a>(&'a self, uid: &'a str) -> impl Iterator<Item = &'a Arc<Event>> {
        self.shown_rows().filter(move |row| row.uid.as_deref() == Some(uid))
    }

    /// The zone a series counts its instances in: its own, else its calendar's, else UTC.
    fn series_zone(&self, event: &Event) -> TimeZone {
        zone_among(&self.calendars, event)
    }

    /// Changes what the store keeps of `account`. Kept as it was (the same palette, settings or
    /// list token a pass reads again), there is nothing to keep on disk or show anew; nor to show when
    /// only where its list is read from next moved on.
    fn change_account(&mut self, account: AccountId, change: impl FnOnce(&mut CalendarAccount)) {
        let kept = self.accounts.entry(account).or_default();
        let before = kept.clone();
        change(kept);
        if *kept == before {
            return;
        }
        let is_shown_anew = before.is_shown_unlike(kept);
        self.journal.accounts.insert(account);
        if is_shown_anew {
            self.show_calendars_anew();
        }
    }

    /// The calendars changed, and with them how their events show.
    fn show_calendars_anew(&mut self) {
        self.calendars_revision += 1;
        self.revision += 1;
    }

    /// Shows the families `changed` again: their services' copies with every change on its way
    /// to them made over them.
    fn rebuild(&mut self, changed: impl IntoIterator<Item = EventId>) {
        let families = self.changed_together(changed);
        if families.is_empty() {
            return;
        }
        let shown = self.shown_with(&families, self.requests.values());
        for whole in &families {
            let family = self.rows.take_family(whole);
            self.timeline.remove(&family);
        }
        for whole in &families {
            let family: Vec<Arc<Event>> = shown.family(whole).cloned().collect();
            self.timeline.insert(&family, |event| zone_among(&self.calendars, event));
            for row in family {
                self.rows.insert(row);
            }
        }
        self.revision += 1;
    }

    /// The families of `changed`, and those a change on its way changes with one of them (a move, a
    /// split).
    fn changed_together(&self, changed: impl IntoIterator<Item = EventId>) -> BTreeSet<EventId> {
        let mut families: BTreeSet<EventId> = changed.into_iter().map(|id| id.whole()).collect();
        loop {
            let before = families.len();
            for request in self.requests.values() {
                let touched: Vec<EventId> = request.work.events().collect();
                if touched.iter().any(|whole| families.contains(whole)) {
                    families.extend(touched);
                }
            }
            if families.len() == before {
                return families;
            }
        }
    }

    /// How `families`, whole as [`changed_together`](Self::changed_together) gives them, show with
    /// `requests` made over their services' copies.
    fn shown_with<'a>(
        &self,
        families: &BTreeSet<EventId>,
        requests: impl IntoIterator<Item = &'a Request>,
    ) -> Families {
        let mut shown = Families::default();
        for row in families.iter().flat_map(|whole| self.server.family(whole)) {
            shown.insert(row.clone());
        }
        let zone_of = |event: &Event| self.series_zone(event);
        for request in requests {
            if request.work.events().any(|whole| families.contains(&whole)) {
                overlay::apply(&request.work, &mut shown, &zone_of);
            }
        }
        shown.drop_deleted();
        shown
    }

    /// Shows calendar `id` again: its service's copy with every change on its way to it made over
    /// it; none when its service no longer lists it, or it is on its way off the list.
    fn rebuild_calendar(&mut self, id: CalendarId) {
        let zone_of = |store: &Self| store.calendar(id).and_then(Calendar::time_zone);
        let zone_before = zone_of(self);
        let leaving = self.requests.values().any(|request| request.work == Work::Unsubscribe { calendar: id });
        match self.listed.get(&id).filter(|_| !leaving) {
            Some(listed) => {
                let mut calendar = listed.calendar.clone();
                for request in self.requests.values() {
                    overlay::apply_to_calendar(&request.work, &mut calendar);
                }
                self.calendars.insert(id, calendar);
            }
            None => {
                self.calendars.remove(&id);
            }
        }
        if zone_of(self) != zone_before {
            for whole in self.rows.families_of(id) {
                let family: Vec<Arc<Event>> = self.rows.family(&whole).cloned().collect();
                self.timeline.remove(&family);
                self.timeline.insert(&family, |event| zone_among(&self.calendars, event));
            }
        }
        self.show_calendars_anew();
    }

    /// Takes calendar `id` out with its events and the changes on their way to it.
    fn remove_calendar(&mut self, id: CalendarId) {
        for whole in self.server.families_of(id) {
            for row in self.server.take_family(&whole) {
                self.journal.events.insert(row.id());
            }
        }
        let gone: Vec<RequestId> = self
            .requests
            .values()
            .filter(|request| request.work.calendars().any(|calendar| calendar == id))
            .map(|request| request.id)
            .collect();
        // Families elsewhere a dropped change reached (an event moving in) show without it again.
        let mut changed = self.rows.families_of(id);
        for request in gone {
            if let Some(request) = self.requests.remove(&request) {
                changed.extend(request.work.events());
                self.journal.requests.insert(request.id);
            }
        }
        self.listed.remove(&id);
        self.relisted.remove(&id);
        self.journal.calendars.insert(id);
        self.rebuild(changed);
        self.rebuild_calendar(id);
        self.names.forget_unsaid();
    }
}

/// The zone a series counts its instances in: its own, else that of its calendar among `calendars`,
/// else UTC.
fn zone_among(calendars: &BTreeMap<CalendarId, Calendar>, series: &Event) -> TimeZone {
    let calendars_own = || calendars.get(&series.calendar).and_then(Calendar::time_zone);
    series.time.zone().or_else(calendars_own).unwrap_or(TimeZone::UTC)
}
