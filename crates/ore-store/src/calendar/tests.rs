use std::collections::BTreeMap;

use jiff::civil::date;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use ore_calendar::calendar::{AccessRole, Calendar, CalendarId, Palette, Settings, Swatch};
use ore_calendar::change::EventChanges;
use ore_calendar::event::{Event, EventId};
use ore_calendar::intent::{CalendarIntent, Scope};
use ore_calendar::recurrence::Recurrence;
use ore_calendar::request::{Outcome, Stage};
use ore_calendar::rule::Rule;
use ore_calendar::store::{CalendarChanges, CalendarList, CalendarStore, EventPage, Listing, SavedCalendars};
use ore_calendar::time::{EventTime, InstanceStart, Window};
use ore_core::{AccountId, fixture};

use crate::Database;
use crate::tests::{as_left_by, saved};

const ACCOUNT: AccountId = AccountId(1);
const WORK: CalendarId = CalendarId(1);
const TEAM: CalendarId = CalendarId(2);

fn at(text: &str) -> Timestamp {
    text.parse().unwrap()
}

fn now() -> Timestamp {
    at("2026-12-06T09:00:00Z")
}

fn hour(calendar: CalendarId, remote: &str, start: &str) -> Event {
    let start = at(start);
    let time = EventTime::timed(start, start + SignedDuration::from_hours(1), Some("UTC"));
    Event { title: remote.to_owned(), ..Event::new(calendar, remote, time) }
}

fn standup() -> Event {
    let rule: Rule = "FREQ=WEEKLY;BYDAY=MO".parse().unwrap();
    Event {
        series: ore_calendar::event::Series::Recurring(Recurrence::of(&rule)),
        ..hour(WORK, "standup", "2026-12-07T09:00:00Z")
    }
}

/// Where the standup of 14 December begins by the series' rule.
fn fourteenth() -> InstanceStart {
    InstanceStart::At(at("2026-12-14T09:00:00Z"))
}

fn id(calendar: CalendarId, event: &str, instance: Option<InstanceStart>) -> EventId {
    EventId { calendar, event: event.to_owned(), instance }
}

/// An account's calendars as its sync and the person leave them: its colours and settings, a
/// calendar read through and one glimpsed, a weekly standup with one instance moved, two single
/// events, and a change on its way at each stage: failed, asked and due.
fn synced() -> CalendarStore {
    let mut store = CalendarStore::new();
    let swatch = Swatch { background: "#a4bdfc".to_owned(), foreground: "#1d1d1d".to_owned() };
    store.set_palette(ACCOUNT, Palette { events: BTreeMap::from([("1".to_owned(), swatch)]), ..Palette::default() });
    store.set_settings(ACCOUNT, Settings { default_event_minutes: 30, reminds_answered_only: true, adds_calls: true });
    let work = Calendar {
        primary: true,
        access: AccessRole::Owner,
        ..Calendar::new(CalendarId(0), ACCOUNT, "me@example.com", "Me")
    };
    let team = Calendar { access: AccessRole::Writer, ..Calendar::new(CalendarId(0), ACCOUNT, "team", "Team") };
    let list = CalendarList {
        calendars: vec![work, team],
        removed: Vec::new(),
        complete: true,
        token: Some("list-1".to_owned()),
    };
    store.apply_calendar_list(ACCOUNT, list);

    let mut moved = standup().instance_row(fourteenth(), &TimeZone::UTC);
    moved.remote = "standup_20261214T090000Z".to_owned();
    moved.time = hour(WORK, "", "2026-12-14T10:00:00Z").time;
    let events = vec![standup(), moved, hour(WORK, "review", "2026-12-09T13:00:00Z")];
    let listing = Some(Listing::Read { token: "events-1".to_owned() });
    store.apply_events(EventPage { calendar: WORK, events, removed: Vec::new(), listing });
    let events = vec![hour(TEAM, "lunch", "2026-12-08T05:00:00Z")];
    store.apply_events(EventPage { calendar: TEAM, events, removed: Vec::new(), listing: Some(Listing::Glimpsed) });

    let mut ids = 0_u128;
    let mut random = move || {
        ids += 1;
        ids
    };
    let created = hour(WORK, "planning", "2026-12-10T09:00:00Z");
    store.apply(CalendarIntent::Create { event: Box::new(created), notify: false }, now(), &mut random).unwrap();
    let refused = store.claim(ACCOUNT, now() + SignedDuration::from_secs(5));
    store.answer(&refused[0], Outcome::Refused("Not allowed".to_owned()), now() + SignedDuration::from_secs(6));

    let renamed = EventChanges { title: Some("Team lunch".to_owned()), ..EventChanges::default() };
    let update = CalendarIntent::Update {
        occurrence: id(TEAM, "lunch", None),
        seen: None,
        scope: Scope::ThisEvent,
        changes: renamed,
        notify: false,
    };
    store.apply(update, now() + SignedDuration::from_secs(10), &mut random).unwrap();
    store.claim(ACCOUNT, now() + SignedDuration::from_secs(15));
    let delete = CalendarIntent::Delete {
        occurrence: id(WORK, "standup", Some(fourteenth())),
        scope: Scope::ThisEvent,
        notify: false,
    };
    store.apply(delete, now() + SignedDuration::from_secs(16), &mut random).unwrap();
    store
}

/// What a database holds once each of `all` is written in turn, as a store is loaded from it,
/// its events in the order of their ids.
fn kept(all: &[CalendarChanges]) -> SavedCalendars {
    let (mut accounts, mut calendars, mut events, mut requests) =
        (BTreeMap::new(), BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
    for changes in all {
        for (id, record) in &changes.accounts {
            keep(&mut accounts, *id, record.clone());
        }
        for (id, record) in &changes.calendars {
            keep(&mut calendars, *id, record.clone());
        }
        for (id, record) in &changes.events {
            keep(&mut events, id.clone(), record.as_deref().cloned());
        }
        for (id, record) in &changes.requests {
            keep(&mut requests, *id, record.clone());
        }
    }
    SavedCalendars {
        accounts: accounts.into_iter().collect(),
        calendars: calendars.into_values().collect(),
        events: events.into_values().collect(),
        requests: requests.into_values().collect(),
    }
}

fn keep<K: Ord, V>(records: &mut BTreeMap<K, V>, id: K, record: Option<V>) {
    match record {
        Some(record) => records.insert(id, record),
        None => records.remove(&id),
    };
}

/// What `db` holds, its events in the order of their ids.
fn load(db: &mut Database) -> SavedCalendars {
    let (mut loaded, unreadable) = db.load_calendars().unwrap();
    assert_eq!(unreadable, None);
    loaded.events.sort_by_key(Event::id);
    loaded
}

fn count(db: &Database, table: &str) -> i64 {
    db.connection.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| row.get(0)).unwrap()
}

#[test]
fn a_calendar_store_reads_back_as_it_was_saved() {
    let mut store = synced();
    let changes = store.take_changes();
    let mut db = Database::in_memory().unwrap();
    db.save_calendars(&changes).unwrap();

    let loaded = load(&mut db);
    assert_eq!(loaded, kept(&[changes]));
    let stages: Vec<&Stage> = loaded.requests.iter().map(|request| &request.stage).collect();
    assert!(matches!(stages[..], [Stage::Failed { .. }, Stage::Asked { .. }, Stage::Due { .. }]), "{stages:?}");
    // The services' copies alone: the changes on their way are made over them again on load.
    let rows: Vec<String> = loaded.events.iter().map(|event| event.title.clone()).collect();
    assert_eq!(rows, ["review", "standup", "standup", "lunch"]);

    let reloaded = CalendarStore::load(loaded);
    assert_eq!(reloaded.calendars(), store.calendars());
    assert_eq!(reloaded.account(ACCOUNT), store.account(ACCOUNT));
    let december = Window::days(date(2026, 12, 1), date(2026, 12, 31), &TimeZone::UTC);
    assert_eq!(reloaded.occurrences(december, &TimeZone::UTC), store.occurrences(december, &TimeZone::UTC));
}

#[test]
fn later_changes_replace_and_remove_what_was_saved() {
    let mut store = synced();
    let mut db = Database::in_memory().unwrap();
    let first = store.take_changes();
    db.save_calendars(&first).unwrap();

    store.set_settings(ACCOUNT, Settings::default());
    let removed = vec![id(WORK, "review", None)];
    let listing = Some(Listing::Read { token: "events-2".to_owned() });
    store.apply_events(EventPage { calendar: WORK, events: Vec::new(), removed, listing });
    let failed = store.failed_requests().next().unwrap().id;
    assert!(store.discard(failed));
    let then = store.take_changes();
    db.save_calendars(&then).unwrap();

    let loaded = load(&mut db);
    assert_eq!(loaded, kept(&[first, then]));
    assert!(loaded.events.iter().all(|event| event.remote != "review"));
    assert_eq!(loaded.requests.len(), 2);
}

#[test]
fn a_removed_account_leaves_no_calendar_behind() {
    let mut store = synced();
    let mut db = Database::in_memory().unwrap();
    db.save_calendars(&store.take_changes()).unwrap();

    store.remove_account(ACCOUNT);
    db.save_calendars(&store.take_changes()).unwrap();
    assert_eq!(load(&mut db), SavedCalendars::default());
    for table in ["calendar_account", "calendar", "calendar_event", "calendar_request"] {
        assert_eq!(count(&db, table), 0, "{table}");
    }
}

#[test]
fn a_calendar_gone_takes_its_events_and_changes_with_it() {
    let mut store = synced();
    let mut db = Database::in_memory().unwrap();
    db.save_calendars(&store.take_changes()).unwrap();

    db.save_calendars(&CalendarChanges { calendars: vec![(TEAM, None)], ..CalendarChanges::default() }).unwrap();
    let loaded = load(&mut db);
    assert!(loaded.calendars.iter().all(|listed| listed.calendar.id == WORK));
    assert!(loaded.events.iter().all(|event| event.calendar == WORK));
    assert!(loaded.requests.iter().all(|request| request.work.calendar() == WORK));
    assert_eq!(loaded.requests.len(), 2);
}

#[test]
fn clearing_the_calendars_leaves_the_mail() {
    let mut mail = fixture::demo();
    let mail = mail.take_changes();
    let mut db = Database::in_memory().unwrap();
    db.save(&mail).unwrap();
    db.save_calendars(&synced().take_changes()).unwrap();

    db.clear_calendars().unwrap();
    assert_eq!(load(&mut db), SavedCalendars::default());
    assert_eq!(db.kept().unwrap(), saved(&mail));
}

/// What is left of the calendars of [`synced`] once `damage` is done to the file, and how many
/// changes went with what was: let go of once, the file then holding the rest alone.
fn damaged(damage: &str) -> (SavedCalendars, usize) {
    let mut db = Database::in_memory().unwrap();
    db.save_calendars(&synced().take_changes()).unwrap();
    db.connection.execute_batch(damage).unwrap();
    let (mut left, unreadable) = db.load_calendars().unwrap();
    left.events.sort_by_key(Event::id);
    assert_eq!(load(&mut db), left, "{damage}");
    (left, unreadable.expect(damage).changes)
}

/// The calendars of [`synced`], every one to be read whole from its service again.
fn to_read_again() -> SavedCalendars {
    let mut whole = kept(&[synced().take_changes()]);
    whole.accounts[0].1.list_token = None;
    whole.calendars.iter_mut().for_each(|listed| listed.listing = Listing::Glimpsed);
    whole
}

#[test]
fn an_event_that_cant_be_read_goes_alone_and_is_read_again() {
    for (damage, lost) in [
        ("UPDATE calendar_event SET event = 'elsewhere' WHERE event = 'review'", id(WORK, "review", None)),
        ("UPDATE calendar_event SET body = '{\"remote\": ' WHERE event = 'review'", id(WORK, "review", None)),
        ("UPDATE calendar_event SET instance = 'week:2' WHERE instance != ''", id(WORK, "standup", Some(fourteenth()))),
    ] {
        let mut left = to_read_again();
        left.events.retain(|event| event.id() != lost);
        assert_eq!(damaged(damage), (left, 0), "{damage}");
    }
}

#[test]
fn an_accounts_settings_that_cant_be_read_go_alone() {
    let mut left = to_read_again();
    left.accounts.clear();
    assert_eq!(damaged("UPDATE calendar_account SET palette = '[]'"), (left, 0));
}

#[test]
fn a_change_that_cant_be_read_is_lost_alone() {
    for (damage, lost) in [
        ("UPDATE calendar_request SET stage = 'paused' WHERE stage = 'due'", 2),
        ("UPDATE calendar_request SET reason = NULL WHERE stage = 'failed'", 0),
    ] {
        let mut left = to_read_again();
        left.requests.remove(lost);
        assert_eq!(damaged(damage), (left, 1), "{damage}");
    }
}

#[test]
fn a_calendar_that_cant_be_read_goes_with_its_events_and_the_changes_to_it() {
    for damage in
        ["UPDATE calendar SET body = '{}' WHERE id = 2", "UPDATE calendar SET listing = 'skimmed' WHERE id = 2"]
    {
        let mut left = to_read_again();
        left.calendars.remove(1);
        left.events.retain(|event| event.calendar == WORK);
        left.requests.retain(|request| request.work.calendar() == WORK);
        assert_eq!(damaged(damage), (left, 1), "{damage}");
    }
}

#[test]
fn a_file_from_before_calendars_were_kept_takes_them_once_opened() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let mut mail = fixture::demo();
    let mail = mail.take_changes();
    Database::open(&path).unwrap().save(&mail).unwrap();
    as_left_by(&path, 12);

    let mut db = Database::open(&path).unwrap();
    assert_eq!(load(&mut db), SavedCalendars::default());
    let changes = synced().take_changes();
    db.save_calendars(&changes).unwrap();
    assert_eq!(load(&mut db), kept(&[changes]));
    let mut held = saved(&mail);
    // A file that old held no senders sorted into the Inbox's tabs.
    held.beside.accounts.iter_mut().for_each(|(account, _)| account.sorted.clear());
    assert_eq!(db.kept().unwrap(), held);
}
