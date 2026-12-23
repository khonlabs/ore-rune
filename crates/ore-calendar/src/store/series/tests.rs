use std::collections::BTreeSet;

use jiff::Timestamp;
use jiff::civil::date;
use jiff::tz::TimeZone;
use ore_core::AccountId;

use crate::calendar::{AccessRole, Calendar, CalendarId};
use crate::change::{EventChanges, RecurrenceChange};
use crate::event::{Event, EventId, Series, Status};
use crate::intent::{CalendarIntent, Change, Scope};
use crate::recurrence::Recurrence;
use crate::request::{Answer, HOLD, Outcome};
use crate::store::{CalendarList, CalendarStore, Call, EventPage, Listing};
use crate::time::{EventTime, InstanceStart, Window};

const ACCOUNT: AccountId = AccountId(1);
const WORK: CalendarId = CalendarId(1);

fn at(text: &str) -> Timestamp {
    text.parse().unwrap()
}

fn now() -> Timestamp {
    at("2026-12-06T09:00:00Z")
}

/// An hour from `start` on, in UTC.
fn hour(start: &str) -> EventTime {
    let start = at(start);
    EventTime::timed(start, start + jiff::SignedDuration::from_hours(1), Some("UTC"))
}

/// The Monday series `planning`, 09:00–10:00 from 7 December 2026.
fn mondays() -> Event {
    let rule = "FREQ=WEEKLY;BYDAY=MO".parse().unwrap();
    Event {
        title: "Planning".to_owned(),
        series: Series::Recurring(Recurrence::of(&rule)),
        ..Event::new(WORK, "planning", hour("2026-12-07T09:00:00Z"))
    }
}

/// The row the service has for the instance of `planning` on `day`, as `how` changed it.
fn own_row(day: &str, how: impl FnOnce(Event) -> Event) -> Event {
    let start = InstanceStart::At(at(&format!("{day}T09:00:00Z")));
    let row = mondays().instance_row(start, &TimeZone::UTC);
    how(Event { remote: format!("planning_{start}"), ..row })
}

/// The Mondays of `planning` but for three: the 14th is called otherwise, the 21st is an hour late,
/// and the 28th is deleted.
fn store() -> CalendarStore {
    let mut store = CalendarStore::new();
    let work = Calendar { access: AccessRole::Owner, ..Calendar::new(CalendarId(0), ACCOUNT, "work", "Work") };
    store.apply_calendar_list(ACCOUNT, CalendarList { calendars: vec![work], complete: true, ..Default::default() });
    let events = vec![
        mondays(),
        own_row("2026-12-14", |row| Event { title: "Review".to_owned(), ..row }),
        own_row("2026-12-21", |row| Event { time: hour("2026-12-21T10:00:00Z"), ..row }),
        own_row("2026-12-28", |row| Event { status: Status::Cancelled, ..row }),
    ];
    store.apply_events(EventPage { calendar: WORK, events, removed: Vec::new(), listing: None });
    store
}

fn planning_on(day: &str) -> EventId {
    let instance = Some(InstanceStart::At(at(&format!("{day}T09:00:00Z"))));
    EventId { calendar: WORK, event: "planning".to_owned(), instance }
}

fn change(store: &mut CalendarStore, day: &str, scope: Scope, changes: EventChanges) -> Change {
    let mut next = 0;
    let intent = CalendarIntent::Update { occurrence: planning_on(day), seen: None, scope, changes, notify: false };
    let random = || {
        next += 1;
        next
    };
    store.apply(intent, now(), random).unwrap()
}

fn moved_to(start: &str) -> EventChanges {
    EventChanges { time: Some(hour(start)), ..EventChanges::default() }
}

/// Every request due, asked and done as it was asked.
fn send_all(store: &mut CalendarStore) {
    loop {
        let calls = store.claim(ACCOUNT, now() + HOLD);
        if calls.is_empty() {
            return;
        }
        for call in calls {
            assert_eq!(store.answer(&call, Outcome::Done(Answer::default()), now() + HOLD), None);
        }
    }
}

/// What shows from 7 December 2026 on for five weeks: each title and start.
fn shown(store: &CalendarStore) -> Vec<String> {
    let window = Window::new(at("2026-12-07T00:00:00Z"), at("2027-01-11T00:00:00Z"));
    let shown = store.occurrences(window, &TimeZone::UTC);
    shown.iter().map(|o| format!("{} {}", o.event.title, o.time.instance_start())).collect()
}

const BEFORE: [&str; 4] =
    ["Planning 20261207T090000Z", "Review 20261214T090000Z", "Planning 20261221T100000Z", "Planning 20270104T090000Z"];

#[test]
fn a_series_moved_takes_what_was_changed_or_deleted_on_its_own_with_it() {
    let mut store = store();
    assert_eq!(shown(&store), BEFORE);
    let tuesdays = change(&mut store, "2026-12-07", Scope::AllEvents, moved_to("2026-12-08T11:00:00Z"));
    let after = [
        "Planning 20261208T110000Z",
        "Review 20261215T110000Z",
        // Where it was put by hand, as it was.
        "Planning 20261221T100000Z",
        "Planning 20270105T110000Z",
    ];
    assert_eq!(shown(&store), after, "the one deleted among them");
    send_all(&mut store);
    assert_eq!(shown(&store), after, "the same once its service, which let go of them all, has it");
    store.undo(&tuesdays, now()).unwrap();
    assert_eq!(shown(&store), BEFORE);
    send_all(&mut store);
    assert_eq!(shown(&store), BEFORE);
}

#[test]
fn a_series_moved_twice_still_leaves_out_what_was_deleted() {
    let mut store = store();
    change(&mut store, "2026-12-07", Scope::AllEvents, moved_to("2026-12-07T11:00:00Z"));
    send_all(&mut store);
    let monday = InstanceStart::At(at("2026-12-07T11:00:00Z"));
    let occurrence = EventId { instance: Some(monday), ..planning_on("2026-12-07") };
    let changes = moved_to("2026-12-09T15:00:00Z");
    let again = CalendarIntent::Update { occurrence, seen: None, scope: Scope::AllEvents, changes, notify: false };
    let again = store.apply(again, now(), || 0).unwrap();
    let wednesdays = [
        "Planning 20261209T150000Z",
        "Review 20261216T150000Z",
        "Planning 20261221T100000Z",
        "Planning 20270106T150000Z",
    ];
    assert_eq!(shown(&store), wednesdays);
    send_all(&mut store);
    assert_eq!(shown(&store), wednesdays);
    store.undo(&again, now()).unwrap();
    send_all(&mut store);
    let mondays = [
        "Planning 20261207T110000Z",
        "Review 20261214T110000Z",
        "Planning 20261221T100000Z",
        "Planning 20270104T110000Z",
    ];
    assert_eq!(shown(&store), mondays);
}

#[test]
fn what_was_changed_on_its_own_goes_on_with_its_series_though_another_event_of_it_was_there() {
    let mut store = store();
    let rule = "FREQ=WEEKLY;BYDAY=MO,WE,FR".parse().unwrap();
    let series = Event { series: Series::Recurring(Recurrence::of(&rule)), ..mondays() };
    let wednesday = own_row("2026-12-16", |row| Event { title: "Retro".to_owned(), ..row });
    let events = vec![series, wednesday];
    store.apply_events(EventPage { calendar: WORK, events, removed: Vec::new(), listing: None });
    change(&mut store, "2026-12-07", Scope::AllEvents, moved_to("2026-12-09T09:00:00Z"));
    let titled = |store: &CalendarStore| -> Vec<String> {
        shown(store).into_iter().filter(|shown| !shown.starts_with("Planning")).collect()
    };
    assert_eq!(titled(&store), ["Review 20261216T090000Z", "Retro 20261218T090000Z"]);
    send_all(&mut store);
    assert_eq!(titled(&store), ["Review 20261216T090000Z", "Retro 20261218T090000Z"]);
}

#[test]
fn an_instance_made_longer_on_its_own_stays_so_though_its_series_moves_over_the_day_the_clocks_change() {
    let mut store = store();
    let new_york = Calendar {
        access: AccessRole::Owner,
        zone: Some("America/New_York".to_owned()),
        ..Calendar::new(CalendarId(0), ACCOUNT, "work", "Work")
    };
    store.apply_calendar_list(ACCOUNT, CalendarList { calendars: vec![new_york], ..Default::default() });
    let rule = "FREQ=WEEKLY;BYDAY=SU".parse().unwrap();
    let series = Series::Recurring(Recurrence::of(&rule));
    let trip = Event { series, ..Event::new(WORK, "trip", EventTime::day(date(2026, 10, 25))) };
    // The first of November, an hour longer than the days around it.
    let row = trip.instance_row(InstanceStart::Day(date(2026, 11, 1)), &TimeZone::UTC);
    let weekend = EventTime::AllDay { start: date(2026, 11, 1), end: date(2026, 11, 3) };
    let own = Event { remote: "trip_20261101".to_owned(), time: weekend.clone(), ..row };
    store.apply_events(EventPage { calendar: WORK, events: vec![trip, own], removed: Vec::new(), listing: None });
    let occurrence =
        EventId { calendar: WORK, event: "trip".to_owned(), instance: Some(InstanceStart::Day(date(2026, 10, 25))) };
    let changes = EventChanges { time: Some(EventTime::day(date(2026, 10, 26))), ..EventChanges::default() };
    let mondays = CalendarIntent::Update { occurrence, seen: None, scope: Scope::AllEvents, changes, notify: false };
    store.apply(mondays, now(), || 0).unwrap();
    let window = Window::days(date(2026, 10, 25), date(2026, 11, 8), &TimeZone::UTC);
    let times: Vec<EventTime> = store.occurrences(window, &TimeZone::UTC).into_iter().map(|o| o.time).collect();
    assert_eq!(times, [EventTime::day(date(2026, 10, 26)), weekend]);
}

#[test]
fn the_occurrence_moved_is_where_it_was_put_whatever_was_its_own() {
    let mut store = store();
    change(&mut store, "2026-12-21", Scope::AllEvents, moved_to("2026-12-22T15:00:00Z"));
    let shown = shown(&store);
    assert_eq!(shown.len(), 4, "{shown:?}");
    assert_eq!(shown[2], "Planning 20261222T150000Z", "{shown:?}");
}

#[test]
fn the_occurrence_moved_isnt_replaced_by_one_that_goes_to_the_same_day() {
    // The first of each month goes to the 31st of the one before, and November hasn't one.
    let monthly = Series::Recurring(Recurrence::of(&"FREQ=MONTHLY;BYMONTHDAY=1".parse().unwrap()));
    let series = Event { series: monthly, time: hour("2026-12-01T09:00:00Z"), ..mondays() };
    let first = series.instance_row(series.time.instance_start(), &TimeZone::UTC);
    let first = Event { title: "Review".to_owned(), remote: "first".to_owned(), ..first };
    let mut store = CalendarStore::new();
    let work = Calendar { access: AccessRole::Owner, ..Calendar::new(CalendarId(0), ACCOUNT, "work", "Work") };
    store.apply_calendar_list(ACCOUNT, CalendarList { calendars: vec![work], complete: true, ..Default::default() });
    store.apply_events(read_all(vec![series, first]));
    change(&mut store, "2027-01-01", Scope::AllEvents, moved_to("2026-12-31T09:00:00Z"));
    assert_eq!(shown(&store), ["Planning 20261231T090000Z"]);
}

#[test]
fn a_repeat_chosen_for_an_event_moved_on_its_own_makes_it_once() {
    let mut store = store();
    change(&mut store, "2026-12-14", Scope::ThisEvent, moved_to("2026-12-16T09:00:00Z"));
    let weekdays = Recurrence::of(&"FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR".parse().unwrap());
    let repeat = EventChanges { recurrence: Some(RecurrenceChange::Repeats(weekdays)), ..EventChanges::default() };
    let changed = change(&mut store, "2026-12-14", Scope::AllEvents, repeat);
    let that_week: Vec<String> = shown(&store).into_iter().filter(|shown| shown.contains(" 2026121")).collect();
    let days = [("Planning", 14), ("Planning", 15), ("Review", 16), ("Planning", 17), ("Planning", 18)];
    let on = days.map(|(title, day)| format!("{title} 202612{day}T090000Z"));
    assert_eq!(that_week[that_week.len() - 5..], on);
    assert_eq!(changed.renamed, Some((planning_on("2026-12-14"), Some(planning_on("2026-12-16")))));
}

#[test]
fn what_is_said_of_all_events_is_said_of_those_changed_on_their_own() {
    let mut store = store();
    let title = EventChanges { title: Some("Roadmap".to_owned()), ..EventChanges::default() };
    let longer = EventTime::timed(at("2026-12-07T09:00:00Z"), at("2026-12-07T11:00:00Z"), Some("UTC"));
    let retitled = change(&mut store, "2026-12-07", Scope::AllEvents, EventChanges { time: Some(longer), ..title });
    let titles_and_lengths = |store: &CalendarStore| -> Vec<(String, i64)> {
        let window = Window::new(at("2026-12-07T00:00:00Z"), at("2027-01-11T00:00:00Z"));
        let shown = store.occurrences(window, &TimeZone::UTC).into_iter();
        shown.map(|o| (o.event.title.clone(), o.time.window(&TimeZone::UTC).duration().as_hours())).collect()
    };
    assert_eq!(titles_and_lengths(&store), vec![("Roadmap".to_owned(), 2); 4]);
    assert_eq!(store.requests.len(), 1, "its service does so itself");
    send_all(&mut store);
    store.undo(&retitled, now()).unwrap();
    assert_eq!(shown(&store), BEFORE, "each its own title again");
}

#[test]
fn a_series_carried_on_keeps_what_was_changed_or_deleted_on_its_own_from_there_on() {
    let mut store = store();
    let title = EventChanges { location: Some("Room 4".to_owned()), ..EventChanges::default() };
    change(&mut store, "2026-12-14", Scope::ThisAndFollowing, title);
    assert_eq!(shown(&store), BEFORE);
    send_all(&mut store);
    assert_eq!(shown(&store), BEFORE);
}

#[test]
fn a_series_made_to_happen_once_is_the_event_it_was_made_of() {
    let mut store = store();
    let once = EventChanges { recurrence: Some(RecurrenceChange::Once), ..EventChanges::default() };
    change(&mut store, "2027-01-04", Scope::AllEvents, once);
    assert_eq!(shown(&store), ["Planning 20270104T090000Z"]);
    send_all(&mut store);
    assert_eq!(shown(&store), ["Planning 20270104T090000Z"]);
}

#[test]
fn an_edit_to_an_instance_its_series_no_longer_makes_changes_nothing() {
    let mut store = store();
    let title = EventChanges { title: Some("Alone".to_owned()), ..EventChanges::default() };
    change(&mut store, "2027-01-04", Scope::ThisEvent, title);
    let ended = "FREQ=WEEKLY;UNTIL=20261214T235959Z;BYDAY=MO".parse().unwrap();
    let ended = Event { series: Series::Recurring(Recurrence::of(&ended)), ..mondays() };
    store.apply_events(EventPage { calendar: WORK, events: vec![ended], removed: Vec::new(), listing: None });
    assert!(!shown(&store).iter().any(|shown| shown.starts_with("Alone")), "{:?}", shown(&store));
}

#[test]
fn an_instance_a_series_moved_elsewhere_no_longer_makes_goes_by_the_id_its_service_has_for_it() {
    let mut store = store();
    let tuesdays = "FREQ=WEEKLY;BYDAY=TU".parse().unwrap();
    let series = Series::Recurring(Recurrence::of(&tuesdays));
    let moved = Event { series, time: hour("2026-12-08T11:00:00Z"), ..mondays() };
    let gone = |day: &str| EventId { calendar: WORK, event: own_row(day, |row| row).remote, instance: None };
    let removed = ["2026-12-14", "2026-12-21", "2026-12-28"].map(gone).to_vec();
    store.apply_events(EventPage { calendar: WORK, events: vec![moved], removed, listing: None });
    let tuesdays = ["20261208", "20261215", "20261222", "20261229", "20270105"];
    assert_eq!(shown(&store), tuesdays.map(|day| format!("Planning {day}T110000Z")));
    assert_eq!(store.take_changes().events.iter().filter(|(_, row)| row.is_none()).count(), 3, "off the disk too");
}

/// The deletion of the instance of `planning` on `day`, as its service tells of it, made at `when`.
fn deletion(day: &str, when: &str) -> Event {
    own_row(day, |row| Event { status: Status::Cancelled, updated: Some(at(when)), ..row })
}

/// The one change due, asked of its service.
fn claim_one(store: &mut CalendarStore) -> Call {
    let mut calls = store.claim(ACCOUNT, now() + HOLD);
    assert_eq!(calls.len(), 1, "{calls:?}");
    calls.remove(0)
}

fn read_all(events: Vec<Event>) -> EventPage {
    let listing = Some(Listing::Read { token: "2".to_owned() });
    EventPage { calendar: WORK, events, removed: Vec::new(), listing }
}

#[test]
fn an_instance_found_deleted_stays_so_though_its_series_was_changed_after_it() {
    let mut store = store();
    let changed = Event { title: "Plans".to_owned(), updated: Some(at("2026-12-05T12:00:00Z")), ..mondays() };
    store.apply_events(EventPage { calendar: WORK, events: vec![changed], removed: Vec::new(), listing: None });
    let title = EventChanges { title: Some("Alone".to_owned()), ..EventChanges::default() };
    change(&mut store, "2027-01-04", Scope::ThisEvent, title);
    let call = claim_one(&mut store);
    store.answer(&call, Outcome::Gone, now() + HOLD);
    let on_the_day = |store: &CalendarStore| shown(store).into_iter().any(|shown| shown.ends_with("20270104T090000Z"));
    assert!(!on_the_day(&store));
    store.apply_events(read_all(vec![deletion("2027-01-04", "2026-12-05T11:00:00Z")]));
    assert!(!on_the_day(&store), "{:?}", shown(&store));
}

#[test]
fn an_instance_its_service_didnt_have_shows_again_once_its_series_makes_it() {
    let mut store = store();
    let title = EventChanges { title: Some("Alone".to_owned()), ..EventChanges::default() };
    change(&mut store, "2027-01-04", Scope::ThisEvent, title);
    let call = claim_one(&mut store);
    store.answer(&call, Outcome::Gone, now() + HOLD);
    // It had ended before, and was carried on again.
    store.apply_events(read_all(vec![mondays()]));
    assert_eq!(shown(&store), BEFORE);
}

#[test]
fn the_instances_deleted_with_this_and_the_following_events_show_again_if_the_series_goes_on() {
    let mut store = store();
    let intent =
        CalendarIntent::Delete { occurrence: planning_on("2026-12-14"), scope: Scope::ThisAndFollowing, notify: false };
    store.apply(intent, now(), || 0).unwrap();
    let call = claim_one(&mut store);
    let deleted = call.rows.iter().filter(|row| row.status == Status::Cancelled);
    let deleted: BTreeSet<EventId> = deleted.map(|row| row.id()).collect();
    let own = ["2026-12-14", "2026-12-21", "2026-12-28"];
    assert_eq!(deleted, own.map(planning_on).into(), "its service is asked to");
    store.answer(&call, Outcome::Done(Answer::default()), now() + HOLD);
    assert_eq!(shown(&store), ["Planning 20261207T090000Z"]);
    let removed = own.map(|day| EventId { instance: None, event: own_row(day, |row| row).remote, ..planning_on(day) });
    store.apply_events(EventPage { removed: removed.to_vec(), ..read_all(vec![mondays()]) });
    assert_eq!(shown(&store).len(), 5, "{:?}", shown(&store));
}

#[test]
fn this_and_the_following_events_go_though_another_device_moved_the_series_meanwhile() {
    let moves: [(&str, &[&str]); 3] = [
        ("2026-12-07T08:00:00Z", &["Planning 20261207T080000Z"]),
        ("2026-12-07T11:00:00Z", &["Planning 20261207T110000Z"]),
        // To begin where it was to end already.
        ("2026-12-14T09:00:00Z", &[]),
    ];
    for (first, left) in moves {
        let mut store = store();
        let occurrence = planning_on("2026-12-14");
        let deletion = CalendarIntent::Delete { occurrence, scope: Scope::ThisAndFollowing, notify: false };
        store.apply(deletion, now(), || 0).unwrap();
        let moved = Event { time: hour(first), ..mondays() };
        let on_the_day = InstanceStart::At(at(&format!("2026-12-14T{}", &first[11..])));
        let own = Event { remote: "own".to_owned(), ..moved.instance_row(on_the_day, &TimeZone::UTC) };
        let gone = |day: &str| EventId { instance: None, event: own_row(day, |row| row).remote, ..planning_on(day) };
        let removed = ["2026-12-14", "2026-12-21", "2026-12-28"].map(gone).to_vec();
        store.apply_events(EventPage { removed, ..read_all(vec![moved, own.clone()]) });
        assert_eq!(shown(&store), left, "moved to {first}");

        let call = claim_one(&mut store);
        let deleted = call.rows.iter().filter(|row| row.status == Status::Cancelled);
        let deleted: BTreeSet<EventId> = deleted.map(|row| row.id()).collect();
        assert!(deleted.contains(&own.id()), "its service is asked to: {deleted:?}");
        assert_eq!(deleted.contains(&own.id().whole()), left.is_empty(), "with none left, the series is deleted");
        store.answer(&call, Outcome::Done(Answer::default()), now() + HOLD);
        assert_eq!(shown(&store), left, "moved to {first}, once done");
    }
}
