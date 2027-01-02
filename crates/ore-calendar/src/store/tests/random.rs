//! A person changing two calendars at random, with another device beside them, against a small model
//! of their service: once all is quiet, what shows is what the service has.
//!
//! The model does to a series' instances changed on their own what Google Calendar does: a change to
//! the series is written over those it still makes, and lets go of the others, each told of by its
//! own id alone.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::RangeInclusive;

use jiff::civil::{Date, Weekday, date};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use ore_core::AccountId;

use crate::calendar::{AccessRole, Calendar, CalendarId};
use crate::change::{EventChanges, GuestChanges, RecurrenceChange};
use crate::event::{Attendee, Availability, Event, EventId, Series, Status};
use crate::intent::{CalendarIntent, Change, Scope};
use crate::occurrence::Occurrence;
use crate::recurrence::Recurrence;
use crate::repeat::ending_with;
use crate::request::{Answer, Outcome, Request, RequestId, Setback, Work};
use crate::rule::{Ends, Frequency, NthWeekday, Rule};
use crate::store::{CalendarList, CalendarStore, Call, EventPage, Listing, SavedCalendars};
use crate::time::{EventTime, InstanceStart, Window, add_days};

const ACCOUNT: AccountId = AccountId(1);
const CALENDARS: [CalendarId; 2] = [CalendarId(1), CalendarId(2)];
/// Where a person is, by the zone's name, and a day a few days before its clocks change, if they do.
const PLACES: [(&str, Date); 4] = [
    ("UTC", date(2026, 12, 1)),
    ("Asia/Bangkok", date(2026, 12, 1)),
    ("America/New_York", date(2026, 10, 23)),
    ("Australia/Lord_Howe", date(2026, 9, 25)),
];
const SEEDS: RangeInclusive<u64> = 1..=100;

/// Numbers that come the same each time from the same seed.
struct Dice(u64);

impl Dice {
    fn below(&mut self, sides: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % sides
    }

    fn one_in(&mut self, sides: u64) -> bool {
        self.below(sides) == 0
    }

    fn pick<'a, T>(&mut self, from: &'a [T]) -> Option<&'a T> {
        let len = u64::try_from(from.len()).unwrap();
        (len > 0).then(|| &from[usize::try_from(self.below(len)).unwrap()])
    }
}

/// What the service tells a device of a row it changed.
#[derive(Clone)]
enum Told {
    Row(EventId),
    Removed(EventId),
}

/// The calendars' service, whose calendars are all in one zone.
struct Service {
    zone: TimeZone,
    rows: BTreeMap<EventId, Event>,
    deleted: BTreeSet<EventId>,
    told: Vec<Told>,
}

impl Service {
    fn new(zone: TimeZone) -> Self {
        Self { zone, rows: BTreeMap::new(), deleted: BTreeSet::new(), told: Vec::new() }
    }

    fn put(&mut self, row: Event) -> Event {
        let version = i64::try_from(self.told.len()).unwrap() + 1;
        let id = row.id();
        let remote = match row.series.instance_start() {
            Some(start) => format!("{}_{start}", id.event),
            None => row.remote.to_string(),
        };
        let updated = Timestamp::from_second(version).ok();
        let row = Event { remote: remote.into(), etag: Some(version.to_string().into()), updated, ..row };
        self.rows.insert(id.clone(), row.clone());
        self.told.push(Told::Row(id));
        row
    }

    /// How far a device has read once it was told everything until now.
    fn listing(&self) -> Listing {
        Listing::Read { token: self.told.len().to_string() }
    }

    fn family(&self, whole: &EventId) -> Vec<Event> {
        self.rows.values().filter(|row| row.id().whole() == *whole).cloned().collect()
    }

    fn instances(&self, whole: &EventId) -> Vec<(InstanceStart, Event)> {
        self.family(whole).into_iter().filter_map(|row| Some((row.series.instance_start()?, row))).collect()
    }

    /// Lets go of an instance's own row, told of by its id alone.
    fn let_go(&mut self, row: &Event) {
        self.rows.remove(&row.id());
        let id = EventId { calendar: row.calendar, event: row.remote.clone(), instance: None };
        self.told.push(Told::Removed(id));
    }

    fn take_out(&mut self, whole: &EventId) -> Vec<Event> {
        let family = self.family(whole);
        for row in &family {
            self.let_go(row);
        }
        self.deleted.insert(whole.clone());
        family
    }

    /// The row `target` names, an instance's as its series makes it when it has none.
    fn row(&self, target: &EventId) -> Option<Event> {
        self.rows.get(target).cloned().or_else(|| {
            let (start, series) = (target.instance?, self.rows.get(&target.whole())?);
            series.makes(start, &self.zone).then(|| series.instance_row(start, &self.zone))
        })
    }

    fn change_whole(&mut self, before: &Event, changes: &EventChanges) -> Event {
        let after = self.put(changes.applied_to(before));
        let zone = self.zone.clone();
        // On one day, since a day is not as long as another where the clocks change.
        let length = |time: &EventTime, on| time.moved_to(on, &zone).window(&zone).duration();
        for (start, row) in self.instances(&before.id()) {
            if !after.makes(start, &self.zone) {
                self.let_go(&row);
            } else if row.status != Status::Cancelled {
                let time = if row.time == before.time.moved_to(start, &self.zone) {
                    after.time.moved_to(start, &self.zone)
                } else if row.time.is_all_day() == after.time.is_all_day()
                    && length(&before.time, start) != length(&after.time, start)
                {
                    after.time.moved_to(row.time.instance_start(), &self.zone)
                } else {
                    row.time.clone()
                };
                self.put(Event { time, ..changes.applied_to(&row) });
            }
        }
        after
    }

    /// Does `work`, the first time or once more after its answer was lost.
    fn perform(&mut self, work: &Work) -> Outcome {
        if let Work::Split { series, .. } = work
            && self.rows.get(series).is_some_and(|row| row.series == Series::Single)
        {
            return Outcome::Refused("It doesn’t repeat.".to_owned());
        }
        self.done(work).map_or(Outcome::Gone, Outcome::Done)
    }

    /// What it gave back for `work` once done; none when what it is about isn't there.
    fn done(&mut self, work: &Work) -> Option<Answer> {
        let answer = |event: Event| Answer { events: vec![event], ..Answer::default() };
        match work {
            Work::Create(event) if self.deleted.contains(&event.id()) => None,
            Work::Create(event) => {
                Some(answer(self.rows.get(&event.id()).cloned().unwrap_or_else(|| self.put(event.clone()))))
            }
            Work::Update { target, changes } => {
                let row = self.row(target).filter(|row| row.status != Status::Cancelled)?;
                Some(answer(match target.instance {
                    None => self.change_whole(&row, changes),
                    Some(_) => self.put(changes.applied_to(&row)),
                }))
            }
            Work::Delete { target } => {
                let row = self.row(target)?;
                match target.instance {
                    None => drop(self.take_out(target)),
                    Some(_) => drop(self.put(Event { status: Status::Cancelled, ..row })),
                }
                Some(Answer::default())
            }
            Work::Respond { .. } | Work::ChangeCalendar { .. } | Work::Unsubscribe { .. } => None,
            Work::Move { event, to } => {
                let there = EventId { calendar: *to, ..event.clone() };
                if self.rows.contains_key(event) {
                    self.deleted.remove(&there);
                    for row in self.take_out(event) {
                        self.put(Event { calendar: *to, ..row });
                    }
                }
                let moved = self.rows.get(&there)?.clone();
                Some(Answer { removed: vec![event.clone()], ..answer(moved) })
            }
            Work::Split { series, at, following } => {
                let master = self.rows.get(series)?.clone();
                let Series::Recurring(recurrence) = &master.series else { return None };
                let mut events = Vec::new();
                if *at <= master.time.instance_start() {
                    self.take_out(series);
                } else {
                    if let Some((ending, _)) = recurrence.split(*at, master.time.instance_start(), &self.zone) {
                        let recurrence = Some(RecurrenceChange::Repeats(ending));
                        self.change_whole(&master, &EventChanges { recurrence, ..EventChanges::default() });
                    }
                    // Those of their own are deleted one by one, should the series not end before them.
                    for (_, row) in self.instances(series).into_iter().filter(|(start, _)| start >= at) {
                        self.put(Event { status: Status::Cancelled, ..row });
                    }
                    events.push(self.rows.get(series)?.clone());
                }
                events.extend(following.iter().map(|following| {
                    self.rows.get(&following.id()).cloned().unwrap_or_else(|| self.put(following.clone()))
                }));
                Some(Answer { events, ..Answer::default() })
            }
            Work::Restore(event) => {
                if let Some(start) = event.series.instance_start() {
                    self.rows.get(&event.id().whole()).filter(|series| series.makes(start, &self.zone))?;
                }
                self.deleted.remove(&event.id());
                Some(answer(self.put(event.clone())))
            }
        }
    }
}

/// How asking the service goes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Line {
    Good,
    /// It may not get there, or its answer not back.
    Bad,
    /// The service may be busy, or turn it down, besides.
    Hostile,
}

/// The person's device, the service, and where the device read it up to.
struct World {
    dice: Dice,
    place: (&'static str, Date),
    zone: TimeZone,
    store: CalendarStore,
    disk: Disk,
    service: Service,
    /// What the service answered, not back yet.
    on_the_way: Vec<(Call, Outcome)>,
    /// What the person was told didn't go through.
    told: Vec<Setback>,
    read: usize,
    now: Timestamp,
    ids: u128,
}

fn device(zone: &str) -> CalendarStore {
    let mut store = CalendarStore::new();
    let calendars = ["work", "team"].map(|name| Calendar {
        access: AccessRole::Owner,
        zone: Some(zone.to_owned()),
        ..Calendar::new(CalendarId(0), ACCOUNT, name, name)
    });
    let list = CalendarList { calendars: calendars.to_vec(), complete: true, ..CalendarList::default() };
    store.apply_calendar_list(ACCOUNT, list);
    store
}

/// Fails with the lines only one of `a` and `b` has, unless they are the same.
#[track_caller]
fn assert_same(a: &[String], b: &[String], what: &str) {
    let only = |these: &[String], those: &[String]| -> Vec<String> {
        these.iter().filter(|line| !those.contains(line)).cloned().collect()
    };
    assert!(a == b, "{what}:\n  shown {:#?}\n  not {:#?}", only(a, b), only(b, a));
}

impl World {
    fn new(seed: u64) -> Self {
        // Seeds close together begin alike without a spread.
        let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let place = *dice.pick(&PLACES).unwrap();
        let zone = TimeZone::get(place.0).unwrap();
        let now = place.1.at(9, 0, 0, 0).to_zoned(zone.clone()).unwrap().timestamp();
        let (store, service) = (device(place.0), Service::new(zone.clone()));
        let (on_the_way, told) = (Vec::new(), Vec::new());
        Self { dice, place, zone, store, disk: Disk::default(), service, on_the_way, told, read: 0, now, ids: 0 }
    }

    fn occurrences(&self, store: &CalendarStore) -> Vec<Occurrence> {
        let day = |days: i32| add_days(self.place.1, days).to_zoned(self.zone.clone()).unwrap().timestamp();
        store.occurrences(Window::new(day(-30), day(90)), &self.zone)
    }

    /// What `store` shows, but for what a service alone says of it.
    fn shown_by(&self, store: &CalendarStore) -> Vec<String> {
        let line = |shown: Occurrence| {
            let event = &shown.event;
            let Window { start, end } = shown.time.window(&self.zone);
            let [start, end] = [start, end].map(|at| self.zone.to_datetime(at));
            let days = if shown.time.is_all_day() { "all day " } else { "" };
            let mut guests: Vec<&str> = event.attendees.iter().map(|guest| &*guest.email).collect();
            guests.sort_unstable();
            let (title, location, availability) = (&event.title, &event.location, event.availability);
            format!("{} “{title}” “{location}” {days}{start} {end} {availability:?} {guests:?}", event.calendar.0)
        };
        let mut lines: Vec<String> = self.occurrences(store).into_iter().map(line).collect();
        lines.sort_unstable();
        lines
    }

    fn shown(&self) -> Vec<String> {
        self.shown_by(&self.store)
    }

    fn time(&mut self) -> EventTime {
        let day = add_days(self.place.1, i32::try_from(self.dice.below(21)).unwrap());
        let hour = i8::try_from(self.dice.below(24)).unwrap();
        let start = day.at(hour, 0, 0, 0).to_zoned(self.zone.clone()).unwrap().timestamp();
        let hours = i64::try_from(self.dice.below(3)).unwrap() + 1;
        match self.dice.one_in(6) {
            true => EventTime::day(day),
            false => EventTime::timed(start, start + SignedDuration::from_hours(hours), Some(self.place.0)),
        }
    }

    /// A repeat on the days an event at `time` may be on.
    fn repeat(&mut self, time: &EventTime) -> Recurrence {
        let day = self.zone.to_datetime(time.window(&self.zone).start).date();
        let weekly = |weekdays: &[Weekday], every| Rule {
            weekdays: weekdays.iter().map(|&day| NthWeekday::every(day)).collect(),
            ..Rule::new(Frequency::Weekly, every)
        };
        let rule = match self.dice.below(5) {
            0 => Rule::new(Frequency::Daily, 1),
            1 => weekly(&[Weekday::Monday, Weekday::Wednesday, Weekday::Friday], 1),
            2 => weekly(&[day.weekday()], 2),
            _ => weekly(&[day.weekday()], 1),
        };
        let ends = match self.dice.below(3) {
            0 => Ends::Never,
            1 => Ends::After(2 + u32::try_from(self.dice.below(6)).unwrap()),
            _ => ending_with(add_days(day, 25), time.is_all_day(), &self.zone),
        };
        Recurrence::of(&Rule { ends, ..rule })
    }

    fn word(&mut self) -> String {
        (*self.dice.pick(&["Plan", "Review", "Lunch", "Call", "Trip"]).unwrap()).to_owned()
    }

    fn changes(&mut self, to: &Occurrence) -> EventChanges {
        let time = self.dice.one_in(2).then(|| match (&to.time, self.dice.below(4)) {
            (_, 0) => self.time(),
            (EventTime::Timed { start, end, zone, end_zone }, _) => {
                let by = SignedDuration::from_hours(24 * i64::try_from(self.dice.below(3)).unwrap());
                let later = SignedDuration::from_hours(i64::try_from(self.dice.below(3)).unwrap());
                let (start, end) = (*start + by + later, *end + by + later * 2);
                EventTime::Timed { start, end, zone: zone.clone(), end_zone: end_zone.clone() }
            }
            (EventTime::AllDay { start, end }, _) => {
                EventTime::AllDay { start: add_days(*start, 1), end: add_days(*end, 2) }
            }
        });
        let recurrence = self.dice.one_in(8).then(|| match self.dice.one_in(3) {
            true => RecurrenceChange::Once,
            false => RecurrenceChange::Repeats(self.repeat(time.as_ref().unwrap_or(&to.time))),
        });
        let guests = self.dice.one_in(10).then(|| {
            let guest = *self.dice.pick(&["ploy@example.com", "nok@example.com"]).unwrap();
            match to.event.attendees.iter().any(|attendee| attendee.is(guest)) {
                true => GuestChanges { removed: [guest.to_owned()].into(), ..GuestChanges::default() },
                false => GuestChanges { added: vec![Attendee::new(guest)], ..GuestChanges::default() },
            }
        });
        EventChanges {
            title: self.dice.one_in(3).then(|| self.word()),
            location: self.dice.one_in(3).then(|| self.word()),
            time: time.filter(|time| *time != to.time),
            availability: self.dice.one_in(8).then_some(Availability::Free),
            guests,
            recurrence,
            ..EventChanges::default()
        }
    }

    /// Something a person may do on a device that shows `store`.
    fn intent(&mut self, store: &CalendarStore) -> CalendarIntent {
        let notify = false;
        let calendar = CALENDARS[usize::from(self.dice.one_in(3))];
        let occurrences = self.occurrences(store);
        let Some(shown) = self.dice.pick(&occurrences).filter(|_| !self.dice.one_in(4)) else {
            let time = self.time();
            let series = match self.dice.one_in(3) {
                true => Series::Single,
                false => Series::Recurring(self.repeat(&time)),
            };
            self.ids += 1;
            let event = Event { title: self.word(), series, ..Event::new(calendar, format!("e{}", self.ids), time) };
            return CalendarIntent::Create { event: Box::new(event), notify };
        };
        let occurrence = shown.id();
        let scope = *self.dice.pick(&[Scope::ThisEvent, Scope::ThisAndFollowing, Scope::AllEvents]).unwrap();
        match self.dice.below(8) {
            0 => CalendarIntent::Delete { occurrence, scope, notify },
            1 => CalendarIntent::Move { occurrence, seen: None, to: calendar, changes: self.changes(shown), notify },
            _ => CalendarIntent::Update { occurrence, seen: None, scope, changes: self.changes(shown), notify },
        }
    }

    fn apply(&mut self, intent: CalendarIntent) -> Option<Change> {
        let ids = &mut self.ids;
        let random = || {
            *ids += 1;
            *ids
        };
        self.store.apply(intent, self.now, random).ok()
    }

    /// Whether the occurrence `intent` edited is where the person put it, by the id `change` gives
    /// it, but for one that a repeat chosen with it leaves out.
    fn is_where_put(&self, intent: &CalendarIntent, change: &Change) -> bool {
        let (CalendarIntent::Update { occurrence, changes, .. } | CalendarIntent::Move { occurrence, changes, .. }) =
            intent
        else {
            return true;
        };
        let now = change.renamed.as_ref().map_or(Some(occurrence), |(_, now)| now.as_ref());
        now.and_then(|now| self.store.occurrence(now)).map_or(changes.recurrence.is_some(), |shown| {
            // A series is at a time of day, the first of two where the clocks show it twice.
            let on_the_clock = |time: &EventTime| self.zone.to_datetime(time.window(&self.zone).start);
            changes.time.as_ref().is_none_or(|time| on_the_clock(&shown.time) == on_the_clock(time))
                && changes.title.as_ref().is_none_or(|title| shown.event.title == *title)
        })
    }

    /// Time passes until everything waiting is due, and what is due is asked.
    fn ask(&mut self, line: Line) {
        self.hear();
        self.now += SignedDuration::from_hours(2);
        for call in self.store.claim(ACCOUNT, self.now) {
            let outcome = match (line, self.dice.below(10)) {
                (Line::Bad | Line::Hostile, 0) => Outcome::Unreachable,
                (Line::Bad | Line::Hostile, 1) => {
                    self.service.perform(&call.work);
                    Outcome::Unreachable
                }
                (Line::Hostile, 2) => Outcome::Trouble("busy".to_owned()),
                (Line::Hostile, 3) => Outcome::Refused("no".to_owned()),
                _ => self.service.perform(&call.work),
            };
            self.on_the_way.push((call, outcome));
        }
    }

    fn hear(&mut self) {
        for (call, outcome) in std::mem::take(&mut self.on_the_way) {
            self.told.extend(self.store.answer(&call, outcome, self.now));
        }
    }

    /// Everything waiting is asked and done, and what the person was told couldn't be saved let go.
    fn settle(&mut self) {
        for _ in 0..100 {
            let refused: Vec<RequestId> = self.store.failed_requests().map(|request| request.id).collect();
            for request in refused {
                self.store.discard(request);
            }
            self.ask(Line::Good);
            self.hear();
        }
        assert!(self.store.requests.is_empty(), "left to ask: {:?}", self.store.requests);
    }

    /// The device reads what its service changed since it last did.
    fn sync(&mut self) {
        self.hear();
        for calendar in CALENDARS {
            let (mut events, mut removed) = (Vec::new(), Vec::new());
            for told in &self.service.told[self.read..] {
                match told {
                    Told::Row(id) if id.calendar == calendar => events.extend(self.service.rows.get(id).cloned()),
                    Told::Removed(id) if id.calendar == calendar => {
                        // As it is now: there again, perhaps, under the id it had.
                        let is_there = |row: &Event| row.calendar == calendar && row.remote == id.event;
                        if !self.service.rows.values().any(is_there) {
                            removed.push(id.clone());
                        }
                    }
                    Told::Row(_) | Told::Removed(_) => {}
                }
            }
            self.store.apply_events(EventPage { calendar, events, removed, listing: Some(self.service.listing()) });
        }
        self.read = self.service.told.len();
    }

    /// A device that reads everything the service has anew.
    fn another_device(&self) -> CalendarStore {
        let mut store = device(self.place.0);
        for calendar in CALENDARS {
            let events = self.service.rows.values().filter(|row| row.calendar == calendar).cloned().collect();
            let listing = Some(self.service.listing());
            store.apply_events(EventPage { calendar, events, removed: Vec::new(), listing });
        }
        store
    }

    /// Someone changes the calendars on another device.
    fn change_elsewhere(&mut self) {
        let other = self.another_device();
        let intent = self.intent(&other);
        let here = std::mem::replace(&mut self.store, other);
        let on_the_way = std::mem::take(&mut self.on_the_way);
        self.apply(intent);
        self.settle();
        (self.store, self.on_the_way) = (here, on_the_way);
    }

    /// Ore is closed, before what was asked was answered, and opened again.
    fn reopen(&mut self) {
        self.on_the_way.clear();
        self.disk.write(&mut self.store);
        let opened = self.disk.open(self.place.0);
        assert_same(&self.shown_by(&opened), &self.shown(), "opened as it was closed");
        self.store = opened;
    }
}

/// What the store keeps, record by record.
#[derive(Default)]
struct Disk {
    events: BTreeMap<EventId, Event>,
    requests: BTreeMap<RequestId, Request>,
}

impl Disk {
    fn write(&mut self, store: &mut CalendarStore) {
        let changes = store.take_changes();
        for (id, row) in changes.events {
            match row {
                Some(row) => drop(self.events.insert(id, (*row).clone())),
                None => drop(self.events.remove(&id)),
            }
        }
        for (id, request) in changes.requests {
            match request {
                Some(request) => drop(self.requests.insert(id, request)),
                None => drop(self.requests.remove(&id)),
            }
        }
    }

    fn open(&self, zone: &str) -> CalendarStore {
        let listed = device(zone).take_changes().calendars.into_iter().filter_map(|(_, listed)| listed);
        CalendarStore::load(SavedCalendars {
            calendars: listed.collect(),
            events: self.events.values().cloned().collect(),
            requests: self.requests.values().cloned().collect(),
            ..SavedCalendars::default()
        })
    }
}

#[test]
fn what_shows_changes_only_as_the_person_has_it_and_is_what_the_service_has_in_the_end() {
    for seed in SEEDS {
        let mut world = World::new(seed);
        // What was done and not taken back, the latest last, each with what showed before it.
        let mut done: Vec<(Change, Vec<String>)> = Vec::new();
        let mut wanted = world.shown();
        for step in 0..40 {
            let what = match world.dice.below(12) {
                0..=3 => {
                    let intent = world.intent(&world.store.clone());
                    let what = format!("{intent:?}");
                    if let Some(change) = world.apply(intent.clone()) {
                        assert!(world.is_where_put(&intent, &change), "seed {seed}, {what}: {:?}", change.renamed);
                        done.push((change, wanted));
                        wanted = world.shown();
                    }
                    what
                }
                4 => {
                    let taken_back = done.pop().filter(|(change, _)| world.store.undo(change, world.now).is_ok());
                    match taken_back {
                        Some((_, before)) => wanted = before,
                        None => done.clear(),
                    }
                    "taking a change back".to_owned()
                }
                5 | 6 => {
                    world.ask(Line::Bad);
                    "asking".to_owned()
                }
                7 | 8 => {
                    world.hear();
                    "an answer".to_owned()
                }
                9 => {
                    world.sync();
                    "reading".to_owned()
                }
                10 => {
                    world.settle();
                    world.sync();
                    assert_same(&world.shown_by(&world.another_device()), &wanted, &format!("seed {seed}, elsewhere"));
                    "all being quiet".to_owned()
                }
                _ => {
                    world.reopen();
                    done.clear();
                    "opening again".to_owned()
                }
            };
            assert_same(&world.shown(), &wanted, &format!("seed {seed}, step {step}, after {what}"));
            assert_eq!(world.told, [], "seed {seed}, step {step}, after {what}");
        }
    }
}

#[test]
fn every_device_shows_the_same_once_all_is_quiet_whatever_went_wrong_on_the_way() {
    for seed in SEEDS {
        let mut world = World::new(seed);
        let mut done: Vec<Change> = Vec::new();
        for _ in 0..40 {
            match world.dice.below(12) {
                0..=2 => {
                    let intent = world.intent(&world.store.clone());
                    done.extend(world.apply(intent));
                }
                3 => {
                    let taken_back = world.dice.pick(&done).cloned();
                    taken_back.map(|change| world.store.undo(&change, world.now));
                }
                4..=6 => world.ask(Line::Hostile),
                7 | 8 => world.hear(),
                9 => world.sync(),
                10 => world.change_elsewhere(),
                _ => {
                    world.reopen();
                    done.clear();
                }
            }
        }
        world.settle();
        world.sync();
        assert_same(&world.shown(), &world.shown_by(&world.another_device()), &format!("seed {seed}"));
        world.reopen();
    }
}
