//! A calendar service in memory: what the demo accounts' calendars keep in step with, and what
//! calendar syncing is tried against in tests. It keeps calendars and events as a calendar service
//! does and answers in the same terms ([`CalendarSession`]), so everything above a session runs as
//! it does with Google Calendar.
//!
//! Each change to an event takes the next version, and a token is the version a read reached: a
//! read of what changed gives each event changed since as it is now, and those deleted since by
//! their ids. A token from before the service forgot what changed
//! ([`expire_tokens`](DemoCalendar::expire_tokens)), or one it never gave, has the calendar read
//! whole again. Every read comes in one page, and the calendar list is given whole each time. A
//! search finds the events that hold each of its words, without regard to case, in their title,
//! place, details or people, as Google Calendar's does. Beside the list, it keeps the calendars the
//! account may add to it by their ids, without regard to case: those shared with it, and those it
//! took off. When someone is busy it tells from the events of their calendar, when the account lists
//! it or may add it; anyone else's time it doesn't show.
//!
//! A change Ore hands over is made over the service's own copies, as Google Calendar makes it: what
//! another device changed of the same event meanwhile stays, what the change names must still be
//! there, and a calendar gone refuses the event to be put on it. A row that goes (a single event, a
//! series with its instances, or an instance its series no longer makes) is kept aside, and named as
//! gone by its own id alone; a single event or a series can be put back from there. An instance
//! deleted on its own stays, cancelled, as long as its series makes it. A Google Meet call asked for
//! is made at once, the same one for every ask under the same request id.

use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use jiff::Timestamp;
use jiff::tz::TimeZone;
use ore_calendar::busy::{BusyQuery, BusyTimes, FreeBusy, busy_times};
use ore_calendar::event::{Conference, ConferenceStatus, EntryKind, EntryPoint};
use ore_calendar::occurrence::occurrences;
use ore_calendar::request::{Answer, Work};
use ore_calendar::store::{CalendarList, made_over};
use ore_calendar::sync::EventRead;
use ore_calendar::{
    Calendar, CalendarId, Call, Event, EventId, InstanceStart, Palette, Series, Settings, Status, Window,
};
use ore_core::ServerError;
use ore_core::search::fold;

use crate::calendar::{CalendarSession, CallError, EventsRead, NOT_FOUND, Next};

/// Why an event can't go on a calendar the service doesn't have.
const NO_CALENDAR: &str = "The calendar service no longer has the calendar the event was to be on.";

/// What the service reads the time from, for when it last changed each event.
type Clock = Arc<dyn Fn() -> Timestamp + Send + Sync>;

/// A calendar service in memory. Each handle is the same service: one gives sessions to the
/// account's worker ([`session`](Self::session)), another changes it as other devices do.
#[derive(Clone)]
pub struct DemoCalendar {
    service: Arc<Mutex<Service>>,
}

/// A session with a [`DemoCalendar`].
pub struct DemoCalendarSession {
    service: Arc<Mutex<Service>>,
}

struct Service {
    /// The account's calendar list, in its order.
    calendars: Vec<Calendar>,
    /// The calendars the account may add to its list by their ids, that aren't on it.
    shared: Vec<Calendar>,
    /// Each calendar's events, by the calendar's id and then each event's.
    events: BTreeMap<String, BTreeMap<String, Kept>>,
    /// The version of the last change.
    version: u64,
    /// Tokens of versions before this one have run out.
    oldest_token: u64,
    palette: Palette,
    settings: Settings,
    /// What every call meets while it can't be reached or turns Ore away.
    failure: Option<ServerError>,
    clock: Clock,
}

/// An event as the service keeps it, with the version it last changed at.
struct Kept {
    version: u64,
    row: Row,
}

enum Row {
    Live(Event),
    /// Deleted: kept aside to be put back, and named as deleted to reads of what changed.
    Deleted(Event),
}

impl DemoCalendar {
    /// A service with the calendar list `calendars`, no events on them yet, telling the time by
    /// `clock`.
    pub fn new(calendars: Vec<Calendar>, clock: impl Fn() -> Timestamp + Send + Sync + 'static) -> Self {
        let service = Service {
            calendars,
            shared: Vec::new(),
            events: BTreeMap::new(),
            version: 0,
            oldest_token: 0,
            palette: Palette::default(),
            settings: Settings::default(),
            failure: None,
            clock: Arc::new(clock),
        };
        Self { service: Arc::new(Mutex::new(service)) }
    }

    /// The service, giving `palette` as its colours.
    pub fn with_palette(self, palette: Palette) -> Self {
        lock(&self.service).palette = palette;
        self
    }

    /// The service, giving `settings` as the account's.
    pub fn with_settings(self, settings: Settings) -> Self {
        lock(&self.service).settings = settings;
        self
    }

    /// The service, letting the account add `calendars` to its list by their ids, as calendars
    /// shared with it are.
    pub fn with_shared(self, calendars: Vec<Calendar>) -> Self {
        lock(&self.service).shared = calendars;
        self
    }

    pub fn session(&self) -> DemoCalendarSession {
        DemoCalendarSession { service: self.service.clone() }
    }

    /// Lists `calendars` from now on, as calendars added, changed and left elsewhere. One no longer
    /// listed can't be read; it keeps its events should it be listed again.
    pub fn list(&self, calendars: Vec<Calendar>) {
        lock(&self.service).calendars = calendars;
    }

    /// Makes `event` on `calendar`, or changes it, as another device does.
    pub fn put(&self, calendar: &str, event: Event) {
        lock(&self.service).keep(calendar, event);
    }

    /// Deletes the event `id` from `calendar`, a series with its instances, as another device does.
    pub fn delete(&self, calendar: &str, id: &str) {
        lock(&self.service).delete(calendar, id);
    }

    /// Forgets what changed so far: every token given until now has run out.
    pub fn expire_tokens(&self) {
        let mut service = lock(&self.service);
        service.version += 1;
        service.oldest_token = service.version;
    }

    /// Answers every call with `failure` from now on, as a service out of reach or turning Ore
    /// away; none answers as it should again.
    pub fn fail_with(&self, failure: Option<ServerError>) {
        lock(&self.service).failure = failure;
    }

    /// The event `id` on `calendar`, unless it has none or deleted it.
    pub fn event(&self, calendar: &str, id: &str) -> Option<Event> {
        match lock(&self.service).row(calendar, id)? {
            Row::Live(event) => Some(event.clone()),
            Row::Deleted(_) => None,
        }
    }
}

impl CalendarSession for DemoCalendarSession {
    fn calendars(&mut self, _token: Option<&str>) -> Result<CalendarList, ServerError> {
        let service = lock(&self.service);
        service.check()?;
        Ok(CalendarList { calendars: service.calendars.clone(), removed: Vec::new(), complete: true, token: None })
    }

    fn palette(&mut self) -> Result<Palette, ServerError> {
        let service = lock(&self.service);
        service.check()?;
        Ok(service.palette.clone())
    }

    fn settings(&mut self) -> Result<Settings, ServerError> {
        let service = lock(&self.service);
        service.check()?;
        Ok(service.settings)
    }

    fn events(&mut self, calendar: &Calendar, read: &EventRead, page: Option<&str>) -> Result<EventsRead, ServerError> {
        let service = lock(&self.service);
        service.check()?;
        if let Some(page) = page {
            return Err(ServerError::Garbled(format!("“{page}” isn’t a page the calendar service gave.")));
        }
        service.events(calendar, read)
    }

    fn perform(&mut self, call: &Call) -> Result<Answer, CallError> {
        let mut service = lock(&self.service);
        service.check()?;
        service.perform(call)
    }

    fn subscribe(&mut self, remote: &str) -> Result<Calendar, ServerError> {
        let mut service = lock(&self.service);
        service.check()?;
        service.subscribe(remote)
    }

    fn busy(&mut self, query: &BusyQuery) -> Result<BusyTimes, ServerError> {
        let service = lock(&self.service);
        service.check()?;
        Ok(service.busy(query))
    }
}

impl Service {
    fn check(&self) -> Result<(), ServerError> {
        self.failure.clone().map_or(Ok(()), Err)
    }

    fn listed(&self, calendar: &str) -> bool {
        self.calendars.iter().any(|listed| listed.remote == calendar)
    }

    fn row(&self, calendar: &str, id: &str) -> Option<&Row> {
        Some(&self.events.get(calendar)?.get(id)?.row)
    }

    fn rows(&self, calendar: &str) -> impl Iterator<Item = &Kept> {
        self.events.get(calendar).into_iter().flat_map(BTreeMap::values)
    }

    /// Puts the calendar known by `remote` on the account's list, shown with its events: one shared
    /// with the account, or on the list already.
    fn subscribe(&mut self, remote: &str) -> Result<Calendar, ServerError> {
        let named = |calendar: &Calendar| calendar.remote.eq_ignore_ascii_case(remote);
        if let Some(at) = self.shared.iter().position(named) {
            let calendar = self.shared.remove(at);
            self.calendars.push(calendar);
        }
        let listed = self.calendars.iter_mut().find(|calendar| named(calendar));
        let listed = listed.ok_or_else(|| ServerError::Refused(NOT_FOUND.to_owned()))?;
        listed.selected = true;
        listed.hidden = false;
        Ok(listed.clone())
    }

    /// When each person `query` asks about is busy: from the events of their calendar, when the
    /// account lists it or may add it, else unknown.
    fn busy(&self, query: &BusyQuery) -> BusyTimes {
        let calendar_of = |person: &str| {
            self.calendars.iter().chain(&self.shared).find(|calendar| calendar.remote.eq_ignore_ascii_case(person))
        };
        let busy = |person: &String| match calendar_of(person) {
            Some(calendar) => FreeBusy::Busy(self.busy_on(calendar, query.window)),
            None => FreeBusy::Unknown,
        };
        query.people.iter().map(|person| (person.clone(), busy(person))).collect()
    }

    /// When the events of `calendar` have its owner busy in `window`, its days read in its zone.
    fn busy_on(&self, calendar: &Calendar, window: Window) -> Vec<Window> {
        let zone = calendar.time_zone().unwrap_or(TimeZone::UTC);
        let events: Vec<Arc<Event>> = self
            .rows(&calendar.remote)
            .filter_map(|kept| match &kept.row {
                Row::Live(event) => Some(Arc::new(event.clone())),
                Row::Deleted(_) => None,
            })
            .collect();
        let occurrences = occurrences(&events, window, &zone, |_| Some(zone.clone()));
        busy_times(&occurrences, window, &zone)
    }

    /// The event `id` on `calendar`, when it is there and not cancelled.
    fn live(&self, calendar: &str, id: &str) -> Option<&Event> {
        match self.row(calendar, id)? {
            Row::Live(event) if event.status != Status::Cancelled => Some(event),
            Row::Live(_) | Row::Deleted(_) => None,
        }
    }

    /// The row of its own that the instance of `series` at `start` has on `calendar`, if any.
    fn instance(&self, calendar: &str, series: &str, start: InstanceStart) -> Option<&Event> {
        self.rows(calendar).find_map(|kept| match &kept.row {
            Row::Live(event) if event.series == (Series::Instance { series: series.to_owned(), start }) => Some(event),
            Row::Live(_) | Row::Deleted(_) => None,
        })
    }

    /// Whether what `target` names is on `calendar`: the event, or the instance of a series that
    /// is, as long as the series makes it and it isn't cancelled.
    fn has(&self, calendar: &str, target: &EventId) -> bool {
        let Some(event) = self.live(calendar, &target.event) else { return false };
        let Some(start) = target.instance else { return true };
        match self.instance(calendar, &target.event, start) {
            Some(own) => own.status != Status::Cancelled,
            None => event.makes(start, &self.zone_of(calendar, event)),
        }
    }

    /// The zone `event`, on `calendar`, counts its instances in: its own, else its calendar's.
    fn zone_of(&self, calendar: &str, event: &Event) -> TimeZone {
        let listed = || self.calendars.iter().find(|listed| listed.remote == calendar);
        event.time.zone().or_else(|| listed()?.time_zone()).unwrap_or(TimeZone::UTC)
    }

    /// The event or series `whole` on `calendar`, with the instances that have rows of their own.
    fn family(&self, calendar: &str, whole: &EventId) -> Vec<Arc<Event>> {
        let rows = self.rows(calendar).filter_map(|kept| match &kept.row {
            Row::Live(event) => Some(Event { calendar: whole.calendar, ..event.clone() }),
            Row::Deleted(_) => None,
        });
        rows.filter(|event| event.id().whole() == *whole).map(Arc::new).collect()
    }

    /// Keeps `event` on `calendar` as it is now, at the next version: named when an instance
    /// without an id of its own, its call made when one was asked for. Its copy as kept.
    fn keep(&mut self, calendar: &str, mut event: Event) -> Event {
        self.version += 1;
        if let Series::Instance { series, start } = &event.series
            && event.remote.is_empty()
        {
            event.remote = format!("{series}_{}", start.key());
        }
        event.etag = Some(self.version.to_string());
        event.updated = Some((self.clock)());
        if let Some(conference) = &mut event.conference
            && conference.status == Some(ConferenceStatus::Pending)
        {
            *conference = meet(conference.request_id.as_deref().unwrap_or(&event.remote));
        }
        let kept = Kept { version: self.version, row: Row::Live(event.clone()) };
        self.events.entry(calendar.to_owned()).or_default().insert(event.remote.clone(), kept);
        event
    }

    /// Deletes the event `id` from `calendar`, and the instances of its own a series takes with it.
    fn delete(&mut self, calendar: &str, id: &str) {
        let whole = EventId { calendar: CalendarId::default(), event: id.to_owned(), instance: None };
        for row in self.family(calendar, &whole) {
            self.let_go(calendar, &row.remote);
        }
    }

    /// Keeps aside the event `calendar` has under `id`, gone at the next version.
    fn let_go(&mut self, calendar: &str, id: &str) {
        let Some(kept) = self.events.get_mut(calendar).and_then(|rows| rows.get_mut(id)) else { return };
        if let Row::Live(event) = &kept.row {
            self.version += 1;
            *kept = Kept { version: self.version, row: Row::Deleted(event.clone()) };
        }
    }

    /// A page of `calendar`'s events by `read`: the whole of what it asks for.
    fn events(&self, calendar: &Calendar, read: &EventRead) -> Result<EventsRead, ServerError> {
        if !self.listed(&calendar.remote) {
            return Err(ServerError::Refused(format!("The calendar service has no calendar “{}”.", calendar.title())));
        }
        let zone = calendar.time_zone().unwrap_or(TimeZone::UTC);
        let shown = |event: &Event| Event { calendar: calendar.id, ..event.clone() };
        let live = || {
            self.rows(&calendar.remote).filter_map(|kept| match &kept.row {
                Row::Live(event) => Some(event),
                Row::Deleted(_) => None,
            })
        };
        // A series reaches into any time: which of its instances do, the reader works out.
        let reaches = |event: &Event, start: Timestamp, end: Timestamp| {
            matches!(event.series, Series::Recurring(_))
                || event.time.window(&event.time.zone().unwrap_or_else(|| zone.clone())).touches(start, end)
        };
        let (events, removed) = match read {
            EventRead::Between(window) | EventRead::Past(window) => {
                (live().filter(|event| reaches(event, window.start, window.end)).map(shown).collect(), Vec::new())
            }
            EventRead::Since(since) => {
                (live().filter(|event| reaches(event, *since, Timestamp::MAX)).map(shown).collect(), Vec::new())
            }
            EventRead::Matching(words) => {
                let words: Vec<String> = fold(words).split_whitespace().map(str::to_owned).collect();
                let holds = |event: &Event| {
                    let text = fold(&searched_text(event));
                    event.status != Status::Cancelled && words.iter().all(|word| text.contains(word.as_str()))
                };
                (live().filter(|event| holds(event)).map(shown).collect(), Vec::new())
            }
            EventRead::Changes(token) => {
                let Some(after) = self.version_of(token) else { return Ok(EventsRead::Expired) };
                let (mut events, mut removed) = (Vec::new(), Vec::new());
                for kept in self.rows(&calendar.remote).filter(|kept| kept.version > after) {
                    match &kept.row {
                        Row::Live(event) => events.push(shown(event)),
                        Row::Deleted(event) => removed.push(gone(calendar.id, event)),
                    }
                }
                (events, removed)
            }
        };
        let token = match read {
            EventRead::Between(_) | EventRead::Past(_) | EventRead::Matching(_) => None,
            EventRead::Since(_) | EventRead::Changes(_) => Some(format!("v{}", self.version)),
        };
        Ok(EventsRead::Page { events, removed, next: Next::End { token } })
    }

    /// The version `token` was given at, while it works.
    fn version_of(&self, token: &str) -> Option<u64> {
        let version = token.strip_prefix('v')?.parse().ok()?;
        (self.oldest_token..=self.version).contains(&version).then_some(version)
    }

    /// Does what `call` asks, when what it names is still here: the copies it changed, and the rows
    /// gone.
    fn perform(&mut self, call: &Call) -> Result<Answer, CallError> {
        // The calendars the call names that the service still lists, by the store's ids.
        let listed: BTreeMap<CalendarId, String> =
            call.calendars.iter().filter(|(_, c)| self.listed(c)).map(|(id, c)| (*id, c.clone())).collect();
        let no_calendar = || CallError::Server(ServerError::Refused(NO_CALENDAR.to_owned()));
        let calendar = listed.get(&call.work.calendar()).ok_or(match &call.work {
            Work::Create(_) => no_calendar(),
            _ => CallError::Gone,
        })?;
        match &call.work {
            Work::Create(event) => match self.row(calendar, &event.remote) {
                // An earlier try made it, its answer lost.
                Some(Row::Live(made)) => return Ok(there(event.calendar, made)),
                Some(Row::Deleted(_)) => return Err(CallError::Gone),
                None => {}
            },
            Work::Update { target, .. } | Work::Delete { target } | Work::Respond { target, .. } => {
                if !self.has(calendar, target) {
                    return Err(CallError::Gone);
                }
            }
            Work::Move { event, to } => {
                let destination = listed.get(to);
                if !self.has(calendar, event) {
                    // An earlier try moved it, its answer lost; or it is gone.
                    let moved = destination.and_then(|destination| self.live(destination, &event.event));
                    return moved.map(|moved| there(*to, moved)).ok_or(CallError::Gone);
                }
                if destination.is_none() {
                    return Err(no_calendar());
                }
            }
            Work::Split { series, .. } => {
                let series = self.live(calendar, &series.event).ok_or(CallError::Gone)?;
                if !matches!(series.series, Series::Recurring(_)) {
                    let once = "The event doesn’t repeat any more on the calendar service.".to_owned();
                    return Err(CallError::Server(ServerError::Refused(once)));
                }
            }
            Work::Restore(event) => return self.restore(calendar, event),
            Work::ChangeCalendar { change, .. } => {
                let listed =
                    self.calendars.iter_mut().find(|listed| listed.remote == *calendar).ok_or(CallError::Gone)?;
                *listed = change.applied_to(listed);
                return Ok(Answer { calendar: Some(Box::new(listed.clone())), ..Answer::default() });
            }
            // Off the list, its events kept for whoever else follows it, and for adding it back.
            Work::Unsubscribe { .. } => {
                if let Some(at) = self.calendars.iter().position(|listed| listed.remote == *calendar) {
                    let left = self.calendars.remove(at);
                    self.shared.push(left);
                }
                return Ok(Answer::default());
            }
        }
        Ok(self.make(&call.work, &listed))
    }

    /// Makes `work` over the service's own copies of the events it changes, on the calendars `named`
    /// by the store's ids: those it changed, and those gone.
    fn make(&mut self, work: &Work, named: &BTreeMap<CalendarId, String>) -> Answer {
        let family = |whole: EventId| named.get(&whole.calendar).map(|calendar| self.family(calendar, &whole));
        let before: Vec<Arc<Event>> = work.events().filter_map(family).flatten().collect();
        let zone_of = |event: &Event| match named.get(&event.calendar) {
            Some(calendar) => self.zone_of(calendar, event),
            None => TimeZone::UTC,
        };
        let mut after = made_over(work, before.clone(), &zone_of);
        let deleted: Vec<EventId> = after
            .iter()
            .filter(|row| row.status == Status::Cancelled && row.series.instance_start().is_none())
            .map(|row| row.id())
            .collect();
        after.retain(|row| !deleted.contains(&row.id().whole()));

        let mut answer = Answer::default();
        for row in before.iter().filter(|row| !after.iter().any(|kept| kept.id() == row.id())) {
            if let Some(calendar) = named.get(&row.calendar) {
                self.let_go(calendar, &row.remote);
                answer.removed.push(gone(row.calendar, row));
            }
        }
        for row in after.iter().filter(|row| !before.contains(row)) {
            if let Some(calendar) = named.get(&row.calendar) {
                answer.events.push(self.keep(calendar, (**row).clone()));
            }
        }
        answer
    }

    /// Puts `event`, deleted, back on `calendar` as Ore has Google Calendar do it: the copy kept
    /// aside, with what was changed elsewhere before it was deleted, with the status it had; one
    /// there is no copy of, as it was here, and so an instance, of which no more is kept than where
    /// its series puts it.
    fn restore(&mut self, calendar: &str, event: &Event) -> Result<Answer, CallError> {
        let back = match (&event.series, self.row(calendar, &event.remote)) {
            (Series::Instance { series, .. }, _) if self.live(calendar, series).is_none() => {
                return Err(CallError::Gone);
            }
            (Series::Single | Series::Recurring(_), Some(Row::Live(kept) | Row::Deleted(kept))) => {
                Event { calendar: event.calendar, status: event.status, ..kept.clone() }
            }
            _ => event.clone(),
        };
        Ok(Answer { events: vec![self.keep(calendar, back)], ..Answer::default() })
    }
}

/// The service's copy `event`, on `calendar`, as an earlier try left it.
fn there(calendar: CalendarId, event: &Event) -> Answer {
    Answer { events: vec![Event { calendar, ..event.clone() }], ..Answer::default() }
}

/// What `row` goes by once it is gone from `calendar`: the service's own id for it, which doesn't say
/// whose instance it was.
fn gone(calendar: CalendarId, row: &Event) -> EventId {
    EventId { calendar, event: row.remote.clone(), instance: None }
}

/// What of `event` a search looks in: its title, place, details, organizer and guests, each name
/// and address.
fn searched_text(event: &Event) -> String {
    let organizer = event.organizer.iter().flat_map(|person| [person.name.as_deref(), person.email.as_deref()]);
    let guests = event.attendees.iter().flat_map(|guest| [guest.name.as_deref(), Some(guest.email.as_str())]);
    [Some(event.title.as_str()), Some(event.location.as_str()), Some(event.details.as_str())]
        .into_iter()
        .chain(organizer)
        .chain(guests)
        .flatten()
        .collect::<Vec<_>>()
        .join("\n")
}

/// The Google Meet call made for a request asked under `request`: the same one for every ask, with
/// a number to dial in on from the range kept for fiction, and its PIN.
fn meet(request: &str) -> Conference {
    let mut bits = hashed(request);
    let mut letters = |count: usize| -> String {
        (0..count)
            .map(|_| {
                let letter = char::from(b'a' + (bits % 26) as u8);
                bits /= 26;
                letter
            })
            .collect()
    };
    let code = format!("{}-{}-{}", letters(3), letters(4), letters(3));
    let line = 100 + hashed((request, "line")) % 100;
    let pin = hashed((request, "pin")) % 1_000_000_000;
    Conference {
        solution_name: Some("Google Meet".to_owned()),
        solution_type: Some(Conference::GOOGLE_MEET.to_owned()),
        icon: None,
        conference_id: Some(code.clone()),
        status: Some(ConferenceStatus::Made),
        entry_points: vec![
            EntryPoint {
                kind: EntryKind::Video,
                uri: format!("https://meet.google.com/{code}"),
                label: Some(format!("meet.google.com/{code}")),
                code: None,
            },
            EntryPoint {
                kind: EntryKind::Phone,
                uri: format!("tel:+1-213-555-0{line}"),
                label: Some(format!("+1 213-555-0{line}")),
                code: Some(format!("{:03} {:03} {:03}#", pin / 1_000_000, pin / 1000 % 1000, pin % 1000)),
            },
        ],
        notes: None,
        request_id: Some(request.to_owned()),
    }
}

/// The same number for the same `value`, every time.
fn hashed(value: impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

fn lock(service: &Mutex<Service>) -> MutexGuard<'_, Service> {
    service.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests;
