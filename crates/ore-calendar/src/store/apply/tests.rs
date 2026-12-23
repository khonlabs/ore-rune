use jiff::Timestamp;
use jiff::civil::date;
use jiff::tz::TimeZone;
use ore_core::AccountId;

use crate::calendar::{AccessRole, Calendar, CalendarId};
use crate::change::{CalendarListChange, EventChanges, RecurrenceChange};
use crate::draft::{Draft, Save};
use crate::event::{Attendee, Event, EventId, Kind, KindDetails, Person, Response, Series, Status, WorkPlace};
use crate::intent::{CalendarIntent, IntentError, Notice, Scope, UndoError};
use crate::recurrence::Recurrence;
use crate::request::{HOLD, Outcome, Work};
use crate::rule::Rule;
use crate::store::{CalendarList, CalendarStore, EventPage};
use crate::time::{EventTime, InstanceStart, Window};

const ACCOUNT: AccountId = AccountId(1);
const WORK: CalendarId = CalendarId(1);
const TEAM: CalendarId = CalendarId(2);
const HOLIDAYS: CalendarId = CalendarId(3);

fn at(text: &str) -> Timestamp {
    text.parse().unwrap()
}

fn now() -> Timestamp {
    at("2026-12-06T09:00:00Z")
}

fn calendar(remote: &str, access: AccessRole) -> Calendar {
    Calendar { access, ..Calendar::new(CalendarId(0), ACCOUNT, remote, remote) }
}

fn meeting(calendar: CalendarId, remote: &str) -> Event {
    let time = EventTime::timed(at("2026-12-07T09:00:00Z"), at("2026-12-07T10:00:00Z"), None);
    Event { title: remote.to_owned(), ..Event::new(calendar, remote, time) }
}

/// Mondays 09:00–10:00 UTC from 7 December 2026.
fn mondays() -> Event {
    let rule: Rule = "FREQ=WEEKLY;BYDAY=MO".parse().unwrap();
    let time = EventTime::timed(at("2026-12-07T09:00:00Z"), at("2026-12-07T10:00:00Z"), Some("UTC"));
    Event {
        title: "Planning".to_owned(),
        series: Series::Recurring(Recurrence::of(&rule)),
        ..Event::new(WORK, "planning", time)
    }
}

/// An invitation from Ploy to the team calendar.
fn invitation() -> Event {
    Event {
        attendees: vec![Attendee { is_self: true, ..Attendee::new("team@example.com") }],
        organizer: Some(Person { email: Some("ploy@example.com".to_owned()), ..Person::default() }),
        ..meeting(TEAM, "offsite")
    }
}

/// Calendars `work` (1), `team` (2) and the read-only `holidays` (3); on `work` the meeting
/// `review` and the Monday series `planning`, on `team` the invitation `offsite`.
fn store() -> CalendarStore {
    let mut store = CalendarStore::new();
    let calendars = vec![
        calendar("work", AccessRole::Owner),
        calendar("team", AccessRole::Writer),
        calendar("holidays", AccessRole::Reader),
    ];
    store.apply_calendar_list(ACCOUNT, CalendarList { calendars, complete: true, ..CalendarList::default() });
    let page = |calendar, events| EventPage { calendar, events, removed: Vec::new(), listing: None };
    store.apply_events(page(WORK, vec![meeting(WORK, "review"), mondays()]));
    store.apply_events(page(TEAM, vec![invitation()]));
    store
}

fn id(calendar: CalendarId, event: &str) -> EventId {
    EventId { calendar, event: event.to_owned(), instance: None }
}

fn planning_on(day: &str) -> EventId {
    EventId { instance: Some(InstanceStart::At(at(&format!("{day}T09:00:00Z")))), ..id(WORK, "planning") }
}

fn counter() -> impl FnMut() -> u128 {
    let mut next = 0;
    move || {
        next += 1;
        next
    }
}

fn apply(store: &mut CalendarStore, intent: CalendarIntent) -> Result<crate::intent::Change, IntentError> {
    store.apply(intent, now(), counter())
}

fn retitled(title: &str) -> EventChanges {
    EventChanges { title: Some(title.to_owned()), ..EventChanges::default() }
}

/// Every request due by the end of the hold, asked and done.
fn send_all(store: &mut CalendarStore) {
    loop {
        let calls = store.claim(ACCOUNT, now() + HOLD);
        if calls.is_empty() {
            return;
        }
        for call in calls {
            store.answer(&call, Outcome::Done(Default::default()), now() + HOLD);
        }
    }
}

/// The work of each request waiting, in the order they go.
fn waiting(store: &CalendarStore) -> Vec<Work> {
    store.requests.values().map(|request| request.work.clone()).collect()
}

/// What shows on `work` in the first four weeks of December 2026: each title and start, by start.
fn shown(store: &CalendarStore) -> Vec<(String, Timestamp)> {
    let window = Window::new(at("2026-12-01T00:00:00Z"), at("2026-12-29T00:00:00Z"));
    let mut shown: Vec<(String, Timestamp)> = store
        .occurrences(window, &TimeZone::UTC)
        .into_iter()
        .filter(|occurrence| occurrence.event.calendar == WORK)
        .map(|occurrence| (occurrence.event.title.clone(), occurrence.time.window(&TimeZone::UTC).start))
        .collect();
    shown.sort_by(|a, b| (a.1, &a.0).cmp(&(b.1, &b.0)));
    shown
}

#[test]
fn a_new_event_shows_at_once_and_is_taken_back_unsent_or_deleted_once_sent() {
    let mut store = store();
    let lunch = meeting(WORK, "lunch");
    let change = apply(&mut store, CalendarIntent::Create { event: Box::new(lunch.clone()), notify: false }).unwrap();
    assert_eq!(change.notice, Some(Notice::Added));
    assert!(store.event(&lunch.id()).is_some());
    assert_eq!(store.undo(&change, now()), Ok(()));
    assert!(store.event(&lunch.id()).is_none() && waiting(&store).is_empty(), "never sent");

    let change = apply(&mut store, CalendarIntent::Create { event: Box::new(lunch.clone()), notify: false }).unwrap();
    send_all(&mut store);
    assert_eq!(store.undo(&change, now()), Ok(()));
    assert_eq!(waiting(&store), [Work::Delete { target: lunch.id() }]);
    assert_eq!(store.requests.values().next().map(|request| request.stage.due()), Some(Some(now())), "not held");
    assert!(store.event(&lunch.id()).is_none());
}

#[test]
fn a_change_its_guests_were_told_of_by_email_isnt_taken_back_once_sent() {
    let mut store = store();
    let lunch = meeting(WORK, "lunch");
    let change = apply(&mut store, CalendarIntent::Create { event: Box::new(lunch), notify: true }).unwrap();
    send_all(&mut store);
    assert_eq!(store.undo(&change, now()), Err(UndoError::AlreadySaved));
}

#[test]
fn a_change_to_an_event_deleted_since_for_good_isnt_taken_back() {
    let mut store = store();
    let first = planning_on("2026-12-07");
    let delete = |occurrence: &EventId| CalendarIntent::Delete {
        occurrence: occurrence.clone(),
        scope: Scope::ThisEvent,
        notify: true,
    };
    for occurrence in [id(WORK, "review"), first] {
        let changes = retitled("Design review");
        let edit = CalendarIntent::Update {
            occurrence: occurrence.clone(),
            seen: None,
            scope: Scope::ThisEvent,
            changes,
            notify: false,
        };
        let edited = apply(&mut store, edit).unwrap();
        send_all(&mut store);
        assert!(store.can_undo(&edited));
        apply(&mut store, delete(&occurrence)).unwrap();
        send_all(&mut store);
        assert!(!store.can_undo(&edited));
        assert_eq!(store.undo(&edited, now()), Err(UndoError::NotFound));
        assert!(waiting(&store).is_empty(), "nothing is asked of what is gone");
    }
}

#[test]
fn a_change_to_an_instance_its_series_ended_before_since_isnt_taken_back() {
    let mut store = store();
    let (second, third) = (planning_on("2026-12-14"), planning_on("2026-12-21"));
    let mut retitle = |occurrence: &EventId| {
        let changes = retitled("Planning, briefly");
        let scope = Scope::ThisEvent;
        let edit = CalendarIntent::Update { occurrence: occurrence.clone(), seen: None, scope, changes, notify: false };
        let edited = apply(&mut store, edit).unwrap();
        send_all(&mut store);
        edited
    };
    let (kept, ended) = (retitle(&second), retitle(&third));
    let end = CalendarIntent::Delete { occurrence: third, scope: Scope::ThisAndFollowing, notify: false };
    apply(&mut store, end).unwrap();
    send_all(&mut store);
    assert_eq!(store.undo(&ended, now()), Err(UndoError::NotFound));
    assert_eq!(store.undo(&kept, now()), Ok(()));
    assert_eq!(waiting(&store), [Work::Update { target: second, changes: retitled("Planning") }]);
}

#[test]
fn a_change_is_past_taking_back_once_its_service_is_asked_for_what_nothing_reverses() {
    let mut store = store();
    let update = |changes, notify| CalendarIntent::Update {
        occurrence: id(WORK, "review"),
        seen: None,
        scope: Scope::AllEvents,
        changes,
        notify,
    };
    let told = apply(&mut store, update(retitled("Design review"), true)).unwrap();
    let quiet = apply(&mut store, update(retitled("Design review 2"), false)).unwrap();
    assert_eq!(store.undo(&told, now()), Err(UndoError::AlreadySaved), "a later change waits on it");
    assert!(!store.is_past_undo(&told), "it can be, once the later one is");

    let calls = store.claim(ACCOUNT, now() + HOLD);
    assert!(store.is_past_undo(&told), "its guests are being told");
    assert!(!store.is_past_undo(&quiet), "it waits for the first");
    store.answer(&calls[0], Outcome::Done(Default::default()), now() + HOLD);
    send_all(&mut store);
    assert!(store.is_past_undo(&told));
    assert!(!store.is_past_undo(&quiet), "the title it had goes back");
    store.remove_account(ACCOUNT);
    assert!(store.is_past_undo(&quiet), "there is no calendar to change back");
}

#[test]
fn a_change_its_service_refused_is_let_go_when_taken_back() {
    let mut store = store();
    let lunch = meeting(WORK, "lunch");
    let change = apply(&mut store, CalendarIntent::Create { event: Box::new(lunch.clone()), notify: true }).unwrap();
    let calls = store.claim(ACCOUNT, now() + HOLD);
    store.answer(&calls[0], Outcome::Refused("Forbidden".to_owned()), now() + HOLD);
    assert!(store.event(&lunch.id()).is_some() && !store.is_past_undo(&change), "kept to try again");
    assert_eq!(store.undo(&change, now() + HOLD), Ok(()));
    assert!(store.event(&lunch.id()).is_none() && waiting(&store).is_empty(), "nothing is left to ask");
}

#[test]
fn a_change_to_a_calendar_gone_with_its_account_isnt_taken_back() {
    let mut store = store();
    let lunch = meeting(WORK, "lunch");
    let change = apply(&mut store, CalendarIntent::Create { event: Box::new(lunch), notify: false }).unwrap();
    send_all(&mut store);
    store.remove_account(ACCOUNT);
    assert_eq!(store.undo(&change, now()), Err(UndoError::NotFound));
    assert!(store.requests.is_empty(), "nothing is asked of a calendar that isn't here");
}

#[test]
fn a_move_from_a_calendar_since_gone_from_the_list_isnt_taken_back() {
    let mut store = store();
    let lunch = meeting(TEAM, "lunch");
    store.apply_events(EventPage { calendar: TEAM, events: vec![lunch], removed: Vec::new(), listing: None });
    let intent = CalendarIntent::Move {
        occurrence: id(TEAM, "lunch"),
        seen: None,
        to: WORK,
        changes: EventChanges::default(),
        notify: false,
    };
    let change = apply(&mut store, intent).unwrap();
    send_all(&mut store);
    let removed = vec!["team".to_owned()];
    store.apply_calendar_list(ACCOUNT, CalendarList { removed, ..CalendarList::default() });
    assert!(store.calendar(TEAM).is_none());
    assert_eq!(store.undo(&change, now()), Err(UndoError::NotFound));
    assert!(store.requests.is_empty(), "nothing is asked of a calendar that isn't here");
    assert!(store.event(&id(WORK, "lunch")).is_some(), "it stays where it went, not lost on the way back");
}

#[test]
fn an_edit_shows_at_once_says_what_it_did_and_is_reversed_once_sent() {
    let mut store = store();
    let review = id(WORK, "review");
    let moved = EventTime::timed(at("2026-12-07T11:00:00Z"), at("2026-12-07T12:00:00Z"), None);
    let only_time = EventChanges { time: Some(moved), ..EventChanges::default() };
    let intent = |changes| CalendarIntent::Update {
        occurrence: review.clone(),
        seen: None,
        scope: Scope::AllEvents,
        changes,
        notify: false,
    };
    assert_eq!(apply(&mut store, intent(only_time)).unwrap().notice, Some(Notice::Moved));
    let change = apply(&mut store, intent(retitled("Design review"))).unwrap();
    assert_eq!(change.notice, Some(Notice::Changed));
    assert_eq!(store.event(&review).map(|row| row.title.clone()).as_deref(), Some("Design review"));
    send_all(&mut store);
    store.undo(&change, now()).unwrap();
    assert_eq!(store.event(&review).map(|row| row.title.clone()).as_deref(), Some("review"));
    assert_eq!(apply(&mut store, intent(EventChanges::default())), Err(IntentError::Unchanged));
}

#[test]
fn an_edit_to_this_event_gives_the_instance_a_row_of_its_own_and_leaves_the_others() {
    let mut store = store();
    let second = planning_on("2026-12-14");
    let intent = |changes| CalendarIntent::Update {
        occurrence: second.clone(),
        seen: None,
        scope: Scope::ThisEvent,
        changes,
        notify: false,
    };
    apply(&mut store, intent(retitled("Planning (long)"))).unwrap();
    let titles: Vec<String> = shown(&store).into_iter().map(|(title, _)| title).collect();
    assert_eq!(titles, ["Planning", "review", "Planning (long)", "Planning", "Planning"]);
    assert!(matches!(&store.event(&second).unwrap().series, Series::Instance { .. }));
    let repeats = EventChanges { recurrence: Some(crate::change::RecurrenceChange::Once), ..EventChanges::default() };
    assert_eq!(apply(&mut store, intent(repeats)), Err(IntentError::RepeatsWholeSeries));
}

#[test]
fn an_edit_to_all_events_moves_the_series_as_the_occurrence_moved() {
    let mut store = store();
    let third = planning_on("2026-12-21");
    let tuesday = EventTime::timed(at("2026-12-22T10:00:00Z"), at("2026-12-22T11:00:00Z"), Some("UTC"));
    let changes = EventChanges { time: Some(tuesday), ..EventChanges::default() };
    apply(
        &mut store,
        CalendarIntent::Update { occurrence: third, seen: None, scope: Scope::AllEvents, changes, notify: false },
    )
    .unwrap();
    let starts: Vec<Timestamp> = shown(&store).into_iter().skip(1).map(|(_, start)| start).collect();
    assert_eq!(
        starts,
        [at("2026-12-08T10:00:00Z"), at("2026-12-15T10:00:00Z"), at("2026-12-22T10:00:00Z")],
        "Tuesdays at 10:00 from the first week, the rule following"
    );
}

#[test]
fn a_series_moves_as_far_as_the_person_moved_it_though_another_device_moved_that_occurrence_since() {
    let hour = |start: &str| EventTime::timed(at(start), at(start) + jiff::SignedDuration::from_hours(1), Some("UTC"));
    let second = planning_on("2026-12-14");
    for scope in [Scope::AllEvents, Scope::ThisAndFollowing] {
        let mut store = store();
        let mut draft = Draft::of(&store.occurrence(&second).unwrap());
        let start = second.instance.unwrap();
        let elsewhere = Event {
            time: hour("2026-12-15T09:00:00Z"),
            series: Series::Instance { series: mondays().remote, start },
            ..Event::new(WORK, "planning_moved", hour("2026-12-15T09:00:00Z"))
        };
        store.apply_events(EventPage { calendar: WORK, events: vec![elsewhere], removed: Vec::new(), listing: None });

        draft.set_start(at("2026-12-14T10:00:00Z").to_zoned(TimeZone::UTC).datetime(), &TimeZone::UTC);
        let Save::Update { occurrence, seen, changes } = draft.save() else { panic!("it stays on its calendar") };
        let intent = CalendarIntent::Update { occurrence, seen: Some(seen), scope, changes: *changes, notify: false };
        apply(&mut store, intent).unwrap();
        let starts: Vec<Timestamp> = shown(&store).into_iter().skip(2).map(|(_, start)| start).collect();
        let mondays = ["2026-12-14T10:00:00Z", "2026-12-21T10:00:00Z", "2026-12-28T10:00:00Z"].map(at);
        assert_eq!(starts, mondays, "an hour later, {scope:?}");
    }
}

#[test]
fn an_edit_says_which_id_its_occurrence_has_then() {
    let hour = |start: &str| EventTime::timed(at(start), at(start) + jiff::SignedDuration::from_hours(1), Some("UTC"));
    let moved = || EventChanges { time: Some(hour("2026-12-15T11:00:00Z")), ..EventChanges::default() };
    let repeats = |recurrence| EventChanges { recurrence: Some(recurrence), ..EventChanges::default() };
    let on = |rule: &str| repeats(RecurrenceChange::Repeats(Recurrence::of(&rule.parse().unwrap())));
    let second = planning_on("2026-12-14");
    let instance = |event: EventId, start| EventId { instance: Some(InstanceStart::At(at(start))), ..event };
    let edit = |occurrence: &EventId, scope, changes| {
        let mut store = store();
        let intent =
            CalendarIntent::Update { occurrence: occurrence.clone(), seen: None, scope, changes, notify: false };
        let change = apply(&mut store, intent).unwrap();
        if let Some((before, now)) = &change.renamed {
            assert_eq!(before, occurrence);
            assert!(now.as_ref().is_none_or(|now| store.occurrence(now).is_some()), "{now:?}");
        }
        change.renamed.map(|(_, now)| now)
    };
    assert_eq!(edit(&second, Scope::ThisEvent, moved()), None, "its series puts it where it did");
    assert_eq!(edit(&second, Scope::AllEvents, retitled("Plans")), None);
    let tuesday = Some(Some(instance(id(WORK, "planning"), "2026-12-15T11:00:00Z")));
    assert_eq!(edit(&second, Scope::AllEvents, moved()), tuesday);
    let following = edit(&second, Scope::ThisAndFollowing, moved()).flatten().unwrap();
    assert_ne!(following.event, "planning");
    assert_eq!(following.instance, Some(InstanceStart::At(at("2026-12-15T11:00:00Z"))));
    let once = Some(Some(id(WORK, "planning")));
    assert_eq!(edit(&second, Scope::AllEvents, repeats(RecurrenceChange::Once)), once);
    assert_eq!(edit(&second, Scope::AllEvents, on("FREQ=WEEKLY;BYDAY=WE")), Some(None), "left out");
    let review = id(WORK, "review");
    let first = Some(Some(instance(review.clone(), "2026-12-07T09:00:00Z")));
    assert_eq!(edit(&review, Scope::ThisEvent, on("FREQ=DAILY")), first);

    let mut store = store();
    let going =
        CalendarIntent::Move { occurrence: second.clone(), seen: None, to: TEAM, changes: moved(), notify: false };
    let there = instance(id(TEAM, "planning"), "2026-12-15T11:00:00Z");
    assert_eq!(apply(&mut store, going).unwrap().renamed, Some((second, Some(there))));
}

#[test]
fn a_series_that_keeps_its_days_is_left_as_it_is_when_one_of_them_is_dropped_on_another() {
    let mut store = store();
    let weekdays: Rule = "FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR".parse().unwrap();
    let standup =
        Event { remote: "standup".to_owned(), series: Series::Recurring(Recurrence::of(&weekdays)), ..mondays() };
    let page = EventPage { calendar: WORK, events: vec![standup], removed: Vec::new(), listing: None };
    store.apply_events(page);
    let friday = EventId { event: "standup".to_owned(), ..planning_on("2026-12-11") };
    let saturday = EventTime::timed(at("2026-12-12T09:00:00Z"), at("2026-12-12T10:00:00Z"), Some("UTC"));
    let changes = EventChanges { time: Some(saturday), ..EventChanges::default() };
    for scope in [Scope::ThisAndFollowing, Scope::AllEvents] {
        let intent = CalendarIntent::Update {
            occurrence: friday.clone(),
            seen: None,
            scope,
            changes: changes.clone(),
            notify: false,
        };
        assert_eq!(apply(&mut store, intent), Err(IntentError::Unchanged), "{scope:?}: every weekday still");
    }
    let intent = CalendarIntent::Move { occurrence: friday, seen: None, to: TEAM, changes, notify: false };
    assert_eq!(apply(&mut store, intent).unwrap().requests().count(), 1, "moved, with nothing to edit there");
}

#[test]
fn an_edit_to_this_and_the_following_events_carries_the_series_on_as_a_new_one() {
    let mut store = store();
    let third = planning_on("2026-12-21");
    let intent = |occurrence, title| CalendarIntent::Update {
        occurrence,
        seen: None,
        scope: Scope::ThisAndFollowing,
        changes: retitled(title),
        notify: false,
    };
    let change = apply(&mut store, intent(third, "Roadmap")).unwrap();
    assert_eq!(change.notice, Some(Notice::EventsChanged));
    let titles: Vec<String> = shown(&store).into_iter().map(|(title, _)| title).collect();
    assert_eq!(titles, ["Planning", "review", "Planning", "Roadmap", "Roadmap"]);
    let Work::Split { following: Some(following), .. } = &waiting(&store)[0] else { panic!("{:?}", waiting(&store)) };
    assert_ne!(following.remote, "planning");
    assert_eq!(store.undo(&change, now()), Ok(()), "taken back unsent");
    send_all(&mut store);
    let first = apply(&mut store, intent(planning_on("2026-12-07"), "Roadmap")).unwrap();
    assert_eq!(first.notice, Some(Notice::Changed), "from the first instance on is the whole series");
    assert!(matches!(&waiting(&store)[0], Work::Update { target, .. } if *target == id(WORK, "planning")));
    send_all(&mut store);
    let again = apply(&mut store, intent(planning_on("2026-12-14"), "Roadmap"));
    assert_eq!(again, Err(IntentError::Unchanged), "nothing to split the series for");
    let split = apply(&mut store, intent(planning_on("2026-12-14"), "Goals")).unwrap();
    send_all(&mut store);
    assert_eq!(store.undo(&split, now()), Err(UndoError::AlreadySaved), "a split isn't known to come back whole");
}

#[test]
fn deleting_this_and_the_following_events_ends_the_series_before_the_instance() {
    let mut store = store();
    let change = apply(
        &mut store,
        CalendarIntent::Delete { occurrence: planning_on("2026-12-21"), scope: Scope::ThisAndFollowing, notify: false },
    )
    .unwrap();
    assert_eq!(change.notice, Some(Notice::EventsDeleted));
    let starts: Vec<Timestamp> = shown(&store).into_iter().map(|(_, start)| start).collect();
    assert_eq!(starts, [at("2026-12-07T09:00:00Z"), at("2026-12-07T09:00:00Z"), at("2026-12-14T09:00:00Z")]);
    let by_day =
        EventId { instance: Some(InstanceStart::Day(jiff::civil::date(2026, 12, 21))), ..id(WORK, "planning") };
    let intent = CalendarIntent::Delete { occurrence: by_day, scope: Scope::ThisAndFollowing, notify: false };
    assert_eq!(apply(&mut store, intent), Err(IntentError::NotFound), "a day names no instance of a timed series");
}

#[test]
fn a_deleted_event_of_ones_own_comes_back_with_undo_and_an_invitation_doesnt_once_sent() {
    let mut store = store();
    let review = id(WORK, "review");
    let delete = |occurrence| CalendarIntent::Delete { occurrence, scope: Scope::AllEvents, notify: false };
    let change = apply(&mut store, delete(review.clone())).unwrap();
    assert_eq!(change.notice, Some(Notice::Deleted));
    assert!(store.event(&review).is_none());
    send_all(&mut store);
    store.undo(&change, now()).unwrap();
    assert!(matches!(&waiting(&store)[..], [Work::Restore(event)] if event.id() == review));
    assert!(store.event(&review).is_some());

    let offsite = apply(&mut store, delete(id(TEAM, "offsite"))).unwrap();
    send_all(&mut store);
    assert_eq!(store.undo(&offsite, now()), Err(UndoError::AlreadySaved));
    let series = apply(&mut store, delete(planning_on("2026-12-14"))).unwrap();
    assert!(store.event(&id(WORK, "planning")).is_none(), "all events of the series");
    send_all(&mut store);
    assert_eq!(store.undo(&series, now()), Err(UndoError::AlreadySaved));
}

#[test]
fn a_deleted_event_comes_back_as_sure_to_happen_as_it_was() {
    let mut store = store();
    let maybe = Event { status: Status::Tentative, ..meeting(WORK, "review") };
    store.apply_events(EventPage { calendar: WORK, events: vec![maybe], removed: Vec::new(), listing: None });
    let review = id(WORK, "review");
    let delete = CalendarIntent::Delete { occurrence: review.clone(), scope: Scope::AllEvents, notify: false };
    let change = apply(&mut store, delete).unwrap();
    send_all(&mut store);
    store.undo(&change, now()).unwrap();
    assert_eq!(store.event(&review).map(|event| event.status), Some(Status::Tentative));
}

#[test]
fn an_event_moves_whole_to_another_calendar_of_its_account_and_back_with_undo() {
    let mut store = store();
    let move_to = |to, changes| CalendarIntent::Move {
        occurrence: planning_on("2026-12-14"),
        seen: None,
        to,
        changes,
        notify: false,
    };
    assert_eq!(apply(&mut store, move_to(WORK, EventChanges::default())), Err(IntentError::Unchanged));
    assert_eq!(apply(&mut store, move_to(HOLIDAYS, EventChanges::default())), Err(IntentError::ReadOnly));
    let change = apply(&mut store, move_to(TEAM, retitled("Team planning"))).unwrap();
    assert_eq!(change.notice, Some(Notice::MovedTo(TEAM)));
    assert_eq!(change.requests().count(), 2, "moved, then edited where it went");
    assert!(store.event(&id(WORK, "planning")).is_none());
    assert_eq!(store.event(&id(TEAM, "planning")).map(|row| row.title.clone()).as_deref(), Some("Team planning"));
    store.undo(&change, now()).unwrap();
    assert_eq!(store.event(&id(WORK, "planning")).map(|row| row.title.clone()).as_deref(), Some("Planning"));

    let change = apply(&mut store, move_to(TEAM, retitled("Team planning"))).unwrap();
    send_all(&mut store);
    store.undo(&change, now()).unwrap();
    let reversals = waiting(&store);
    assert!(matches!(&reversals[0], Work::Update { target, .. } if *target == id(TEAM, "planning")), "{reversals:?}");
    assert_eq!(reversals[1], Work::Move { event: id(TEAM, "planning"), to: WORK });
    assert_eq!(store.event(&id(WORK, "planning")).map(|row| row.title.clone()).as_deref(), Some("Planning"));

    let mut other = store.clone();
    let list = vec![Calendar { account: AccountId(2), ..calendar("home", AccessRole::Owner) }];
    other
        .apply_calendar_list(AccountId(2), CalendarList { calendars: list, complete: true, ..CalendarList::default() });
    let home = other.calendar_named(AccountId(2), "home").unwrap().id;
    let intent = CalendarIntent::Move {
        occurrence: id(WORK, "review"),
        seen: None,
        to: home,
        changes: EventChanges::default(),
        notify: false,
    };
    assert_eq!(apply(&mut other, intent), Err(IntentError::OtherAccount));
}

#[test]
fn an_invitation_is_answered_and_only_an_invitation() {
    let mut store = store();
    let respond = |target, response| CalendarIntent::Respond { target, response, comment: None };
    let change = apply(&mut store, respond(id(TEAM, "offsite"), Response::Accepted)).unwrap();
    assert_eq!(change.notice, None);
    assert_eq!(store.event(&id(TEAM, "offsite")).and_then(|row| row.my_response()), Some(Response::Accepted));
    assert_eq!(apply(&mut store, respond(id(TEAM, "offsite"), Response::Accepted)), Err(IntentError::Unchanged));
    assert_eq!(apply(&mut store, respond(id(WORK, "review"), Response::Accepted)), Err(IntentError::NotInvited));
    assert_eq!(apply(&mut store, respond(id(TEAM, "gone"), Response::Accepted)), Err(IntentError::NotFound));
    apply(&mut store, respond(id(TEAM, "offsite"), Response::Declined)).unwrap();
    assert_eq!(waiting(&store).len(), 1, "the later answer replaced the earlier, unsent");
}

#[test]
fn a_calendar_shows_otherwise_at_once() {
    let mut store = store();
    let hide = CalendarIntent::ChangeCalendar { calendar: TEAM, change: CalendarListChange::Selected(false) };
    assert_eq!(apply(&mut store, hide.clone()).unwrap().notice, None);
    assert_eq!(store.calendar(TEAM).map(|calendar| calendar.selected), Some(false));
    assert_eq!(apply(&mut store, hide), Err(IntentError::Unchanged));
    let gone = CalendarIntent::ChangeCalendar { calendar: CalendarId(9), change: CalendarListChange::Hidden(true) };
    assert_eq!(apply(&mut store, gone), Err(IntentError::NotFound));
}

#[test]
fn events_of_a_calendar_the_person_only_reads_arent_changed() {
    let mut store = store();
    let holiday = meeting(HOLIDAYS, "new-year");
    store.apply_events(EventPage {
        calendar: HOLIDAYS,
        events: vec![holiday.clone()],
        removed: Vec::new(),
        listing: None,
    });
    let intent = CalendarIntent::Delete { occurrence: holiday.id(), scope: Scope::AllEvents, notify: false };
    assert_eq!(apply(&mut store, intent), Err(IntentError::ReadOnly));
    let create = CalendarIntent::Create { event: Box::new(meeting(HOLIDAYS, "mine")), notify: false };
    assert_eq!(apply(&mut store, create), Err(IntentError::ReadOnly));
    let invited = Event { calendar: HOLIDAYS, ..invitation() };
    store.apply_events(EventPage { calendar: HOLIDAYS, events: vec![invited], removed: Vec::new(), listing: None });
    let respond =
        CalendarIntent::Respond { target: id(HOLIDAYS, "offsite"), response: Response::Accepted, comment: None };
    assert_eq!(apply(&mut store, respond), Err(IntentError::ReadOnly), "answered on a calendar of its own");
    assert!(waiting(&store).is_empty());
}

#[test]
fn someone_elses_calendar_goes_at_once_and_comes_back_with_undo_until_its_service_has_it() {
    let mut store = store();
    let offsite = id(TEAM, "offsite");
    let remove = CalendarIntent::RemoveCalendar { calendar: TEAM };
    let change = apply(&mut store, remove.clone()).unwrap();
    assert_eq!(change.notice, Some(Notice::CalendarRemoved));
    assert!(store.calendar(TEAM).is_none() && store.event(&offsite).is_none());
    assert_eq!(waiting(&store), [Work::Unsubscribe { calendar: TEAM }]);
    assert_eq!(apply(&mut store, remove.clone()), Err(IntentError::NotFound), "already on its way");
    store.undo(&change, now()).unwrap();
    assert!(store.calendar(TEAM).is_some() && store.event(&offsite).is_some());
    assert!(waiting(&store).is_empty());

    let change = apply(&mut store, remove).unwrap();
    send_all(&mut store);
    assert!(store.listing(TEAM).is_none(), "gone with its events");
    assert_eq!(store.undo(&change, now() + HOLD), Err(UndoError::AlreadySaved));
}

#[test]
fn an_accounts_own_calendars_stay_in_its_list() {
    let mut store = store();
    let own = CalendarIntent::RemoveCalendar { calendar: WORK };
    assert_eq!(apply(&mut store, own), Err(IntentError::OwnCalendar));
    let primary = Calendar { primary: true, ..calendar("me@example.com", AccessRole::Writer) };
    let mut list = store.calendars().into_iter().cloned().collect::<Vec<_>>();
    list.push(primary);
    store.apply_calendar_list(ACCOUNT, CalendarList { calendars: list, complete: true, ..CalendarList::default() });
    let primary = store.calendar_named(ACCOUNT, "me@example.com").unwrap().id;
    assert_eq!(apply(&mut store, CalendarIntent::RemoveCalendar { calendar: primary }), Err(IntentError::OwnCalendar));
    let gone = CalendarIntent::RemoveCalendar { calendar: CalendarId(9) };
    assert_eq!(apply(&mut store, gone), Err(IntentError::NotFound));
}

#[test]
fn a_calendar_added_by_its_id_joins_the_list_unread_and_leaves_the_lists_token() {
    let mut store = store();
    store.apply_calendar_list(ACCOUNT, CalendarList { token: Some("list-1".to_owned()), ..CalendarList::default() });
    let added = store.take_added(ACCOUNT, calendar("lunch@example.com", AccessRole::FreeBusyReader));
    assert_eq!(added, CalendarId(4));
    assert_eq!(store.calendar(added).map(|calendar| calendar.remote.as_str()), Some("lunch@example.com"));
    assert_eq!(store.listing(added), Some(&crate::store::Listing::Unread));
    assert_eq!(store.account(ACCOUNT).and_then(|account| account.list_token.as_deref()), Some("list-1"));
    let again = store.take_added(ACCOUNT, calendar("lunch@example.com", AccessRole::FreeBusyReader));
    assert_eq!(again, added, "one already listed keeps its id");
}

#[test]
fn a_calendar_added_back_before_its_removal_reached_its_service_stays() {
    let mut store = store();
    let change = apply(&mut store, CalendarIntent::RemoveCalendar { calendar: TEAM }).unwrap();
    assert_eq!(store.take_added(ACCOUNT, calendar("team", AccessRole::Writer)), TEAM);
    assert!(store.calendar(TEAM).is_some() && store.event(&id(TEAM, "offsite")).is_some());
    assert!(waiting(&store).is_empty(), "taking it off is let go");
    assert_eq!(store.undo(&change, now()), Err(UndoError::AlreadySaved));
    assert!(store.calendar(TEAM).is_some());
}

#[test]
fn whole_days_of_a_kind_that_cant_be_all_day_go_from_midnight_to_midnight() {
    let mut store = store();
    let bangkok = Calendar { zone: Some("Asia/Bangkok".to_owned()), ..calendar("work", AccessRole::Owner) };
    store.apply_calendar_list(ACCOUNT, CalendarList { calendars: vec![bangkok], ..CalendarList::default() });
    let days = |start: i8, end: i8| EventTime::AllDay { start: date(2026, 12, start), end: date(2026, 12, end) };
    let midnights = |start: &str, end: &str| EventTime::timed(at(start), at(end), Some("Asia/Bangkok"));
    let away = Event { kind: Kind::OutOfOffice(KindDetails::default()), ..Event::new(WORK, "away", days(7, 9)) };
    let mut made = |event: Event| {
        apply(&mut store, CalendarIntent::Create { event: Box::new(event), notify: false }).unwrap();
        match waiting(&store).pop() {
            Some(Work::Create(event)) => event,
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(made(away.clone()).time, midnights("2026-12-06T17:00:00Z", "2026-12-08T17:00:00Z"));
    let at_home = Kind::WorkingLocation(WorkPlace::Home);
    let week = Event { remote: "week".to_owned(), kind: at_home.clone(), time: days(7, 12), ..away.clone() };
    assert_eq!(made(week).time, midnights("2026-12-06T17:00:00Z", "2026-12-11T17:00:00Z"));
    let day = Event { remote: "day".to_owned(), kind: at_home, time: days(7, 8), ..away.clone() };
    assert_eq!(made(day).time, days(7, 8), "a place for a day is said of the day");
    let until = |until: &str| {
        let rule: Rule = format!("FREQ=WEEKLY;UNTIL={until}").parse().unwrap();
        Series::Recurring(Recurrence::of(&rule))
    };
    let focus = Event { remote: "focus".to_owned(), series: until("20261221"), time: days(7, 8), ..away };
    assert_eq!(made(focus).series, until("20261221T165959Z"), "it ends as its kind of time is written");
}

#[test]
fn an_event_stays_on_its_calendar_when_someone_else_organizes_it_or_its_kind_goes_nowhere() {
    let mut store = store();
    let away = Event { kind: Kind::OutOfOffice(KindDetails::default()), ..meeting(WORK, "away") };
    store.apply_events(EventPage { calendar: WORK, events: vec![away], removed: Vec::new(), listing: None });
    for (event, to) in [(id(TEAM, "offsite"), WORK), (id(WORK, "away"), TEAM)] {
        let changes = EventChanges::default();
        let moved = CalendarIntent::Move { occurrence: event, seen: None, to, changes, notify: false };
        assert_eq!(apply(&mut store, moved), Err(IntentError::StaysOnCalendar));
    }
    assert!(store.requests.is_empty());
}
