use jiff::Timestamp;
use ore_core::AccountId;

use crate::calendar::{AccessRole, Calendar, CalendarId};
use crate::change::{EventChanges, RecurrenceChange};
use crate::event::{Attendee, Event, EventId, Series};
use crate::intent::{CalendarIntent, Change, Scope};
use crate::recurrence::Recurrence;
use crate::request::{Answer, HOLD, Outcome, RequestId, Setback, Work};
use crate::rule::Rule;
use crate::store::{CalendarList, CalendarStore, Call, EventPage};
use crate::time::{EventTime, InstanceStart};

const ACCOUNT: AccountId = AccountId(1);
const WORK: CalendarId = CalendarId(1);
const TEAM: CalendarId = CalendarId(2);

fn at(text: &str) -> Timestamp {
    text.parse().unwrap()
}

fn now() -> Timestamp {
    at("2026-12-06T09:00:00Z")
}

fn meeting(remote: &str) -> Event {
    let time = EventTime::timed(at("2026-12-07T09:00:00Z"), at("2026-12-07T10:00:00Z"), None);
    Event { title: remote.to_owned(), ..Event::new(WORK, remote, time) }
}

/// Calendars `work` (1), with the meeting `review` on it, and `team` (2).
fn store() -> CalendarStore {
    let mut store = CalendarStore::new();
    let calendar =
        |name: &str| Calendar { access: AccessRole::Owner, ..Calendar::new(CalendarId(0), ACCOUNT, name, name) };
    let calendars = vec![calendar("work"), calendar("team")];
    store.apply_calendar_list(ACCOUNT, CalendarList { calendars, complete: true, ..Default::default() });
    store.apply_events(EventPage {
        calendar: WORK,
        events: vec![meeting("review")],
        removed: Vec::new(),
        listing: None,
    });
    store
}

fn id(calendar: CalendarId, event: &str) -> EventId {
    EventId { calendar, event: event.to_owned(), instance: None }
}

fn title(store: &CalendarStore, id: &EventId) -> Option<String> {
    store.event(id).map(|row| row.title.clone())
}

fn retitled(title: &str) -> EventChanges {
    EventChanges { title: Some(title.to_owned()), ..EventChanges::default() }
}

fn create(store: &mut CalendarStore, event: Event) -> Change {
    store.apply(CalendarIntent::Create { event: Box::new(event), notify: false }, now(), || 0).unwrap()
}

fn update(store: &mut CalendarStore, occurrence: EventId, changes: EventChanges) -> Change {
    let intent = CalendarIntent::Update { occurrence, seen: None, scope: Scope::AllEvents, changes, notify: false };
    store.apply(intent, now(), || 0).unwrap()
}

fn delete(store: &mut CalendarStore, occurrence: EventId) -> Change {
    let intent = CalendarIntent::Delete { occurrence, scope: Scope::AllEvents, notify: false };
    store.apply(intent, now(), || 0).unwrap()
}

fn move_to(store: &mut CalendarStore, occurrence: EventId, to: CalendarId, changes: EventChanges) -> Change {
    let intent = CalendarIntent::Move { occurrence, seen: None, to, changes, notify: false };
    store.apply(intent, now(), || 0).unwrap()
}

/// Claims what is due once the hold is over and gives back the one call.
fn claim_one(store: &mut CalendarStore) -> Call {
    let mut calls = store.claim(ACCOUNT, now() + HOLD);
    assert_eq!(calls.len(), 1, "{calls:?}");
    calls.remove(0)
}

fn refuse(store: &mut CalendarStore, call: &Call) -> Option<Setback> {
    store.answer(call, Outcome::Refused("Forbidden".to_owned()), now() + HOLD)
}

fn take(store: &mut CalendarStore, call: &Call) -> Option<Setback> {
    store.answer(call, Outcome::Done(Answer::default()), now() + HOLD)
}

/// Has the one call due once the hold is over done.
fn take_next(store: &mut CalendarStore) {
    let call = claim_one(store);
    assert_eq!(take(store, &call), None);
}

fn requests(change: &Change) -> Vec<RequestId> {
    change.requests().collect()
}

#[test]
fn an_event_deleted_before_its_service_heard_of_it_is_never_made() {
    let mut store = store();
    let lunch = id(WORK, "lunch");
    create(&mut store, meeting("lunch"));
    move_to(&mut store, lunch, TEAM, retitled("Team lunch"));
    let deleted = delete(&mut store, id(TEAM, "lunch"));
    store.undo(&deleted, now()).unwrap();
    assert_eq!(title(&store, &id(TEAM, "lunch")).as_deref(), Some("Team lunch"), "taken back while it is held");
    delete(&mut store, id(TEAM, "lunch"));
    assert_eq!(store.requests_due(ACCOUNT), Some(now() + HOLD));
    assert!(store.claim(ACCOUNT, now() + HOLD).is_empty(), "nothing is asked");
    assert!(store.requests.is_empty() && store.event(&id(TEAM, "lunch")).is_none());
}

#[test]
fn a_new_event_waits_while_its_deletion_may_be_taken_back() {
    let mut store = store();
    create(&mut store, meeting("lunch"));
    let soon = now() + HOLD / 2;
    let intent = CalendarIntent::Delete { occurrence: id(WORK, "lunch"), scope: Scope::AllEvents, notify: false };
    let deleted = store.apply(intent, soon, || 0).unwrap();
    assert!(store.claim(ACCOUNT, now() + HOLD).is_empty(), "not made only to be deleted");
    assert_eq!(store.requests_due(ACCOUNT), Some(soon + HOLD));
    store.undo(&deleted, now() + HOLD).unwrap();
    assert!(matches!(claim_one(&mut store).work, Work::Create(_)));
}

#[test]
fn an_event_its_service_may_have_is_deleted_there() {
    let mut store = store();
    create(&mut store, meeting("lunch"));
    let call = claim_one(&mut store);
    delete(&mut store, id(WORK, "lunch"));
    store.answer(&call, Outcome::Unreachable, now());
    let later = store.requests_due(ACCOUNT).unwrap();
    assert!(matches!(store.claim(ACCOUNT, later)[0].work, Work::Create(_)), "it may have been made");
}

#[test]
fn an_edit_refused_is_tried_again_with_the_next_change_and_makes_way_for_it() {
    let mut store = store();
    let review = id(WORK, "review");
    let room = EventChanges { location: Some("Room 4".to_owned()), ..EventChanges::default() };
    let refused = update(&mut store, review.clone(), room.clone());
    let call = claim_one(&mut store);
    assert!(matches!(refuse(&mut store, &call), Some(Setback::NotSaved { .. })));
    assert!(store.claim(ACCOUNT, now() + HOLD).is_empty(), "kept, not asked for again and again");
    assert_eq!(store.event(&review).map(|row| row.location.clone()).as_deref(), Some("Room 4"));

    update(&mut store, review.clone(), retitled("Design review"));
    let again = claim_one(&mut store);
    assert_eq!(vec![again.request], requests(&refused));
    let work = Work::Update { target: review.clone(), changes: room };
    let let_go = Setback::Refused { request: again.request, work: Box::new(work), reason: "Forbidden".to_owned() };
    assert_eq!(refuse(&mut store, &again), Some(let_go));
    take_next(&mut store);
    assert!(store.requests.is_empty(), "the title was saved without it");
    let row = store.event(&review).unwrap();
    assert_eq!((row.title.as_str(), row.location.as_str()), ("Design review", ""));
}

#[test]
fn an_edit_refused_that_a_later_one_overtook_is_let_go_without_a_word() {
    let mut store = store();
    let review = id(WORK, "review");
    update(&mut store, review.clone(), retitled("Design review"));
    let call = claim_one(&mut store);
    update(&mut store, review.clone(), retitled("Review (v2)"));
    assert_eq!(refuse(&mut store, &call), None, "nothing of it is left to save");
    take_next(&mut store);
    assert!(store.requests.is_empty());
    assert_eq!(title(&store, &review).as_deref(), Some("Review (v2)"));

    update(&mut store, review.clone(), retitled("Review (v3)"));
    let call = claim_one(&mut store);
    delete(&mut store, review);
    assert_eq!(refuse(&mut store, &call), None, "nor of one to an event deleted since");
}

#[test]
fn a_new_event_refused_is_asked_for_again_as_it_was_changed_since() {
    let mut store = store();
    let lunch = id(WORK, "lunch");
    let nobody = Attendee::new("nobody@nowhere");
    create(&mut store, Event { attendees: vec![nobody.clone()], ..meeting("lunch") });
    let call = claim_one(&mut store);
    assert!(refuse(&mut store, &call).is_some());
    let without = Event { attendees: Vec::new(), ..meeting("lunch") };
    let with = Event { attendees: vec![nobody], ..meeting("lunch") };
    update(&mut store, lunch.clone(), EventChanges::between(&with, &without));
    let again = claim_one(&mut store);
    assert_eq!(again.work, Work::Create(without.clone()));
    let made = Answer { events: vec![without], ..Answer::default() };
    assert_eq!(store.answer(&again, Outcome::Done(made), now() + HOLD), None);
    take_next(&mut store);
    assert!(store.requests.is_empty());
    assert_eq!(store.event(&lunch).map(|row| row.attendees.len()), Some(0));
}

#[test]
fn a_new_event_refused_and_deleted_is_let_go() {
    let mut store = store();
    create(&mut store, meeting("lunch"));
    let call = claim_one(&mut store);
    refuse(&mut store, &call);
    delete(&mut store, id(WORK, "lunch"));
    assert!(store.claim(ACCOUNT, now() + HOLD).is_empty() && store.requests.is_empty());
}

#[test]
fn what_was_changed_on_the_way_to_a_calendar_that_refused_the_event_is_saved_where_it_stays() {
    let mut store = store();
    move_to(&mut store, id(WORK, "review"), TEAM, retitled("Team review"));
    update(&mut store, id(TEAM, "review"), EventChanges { location: Some("Room 4".to_owned()), ..Default::default() });
    let call = claim_one(&mut store);
    assert!(matches!(refuse(&mut store, &call), Some(Setback::Refused { .. })));
    assert!(store.event(&id(TEAM, "review")).is_none());
    let review = id(WORK, "review");
    assert_eq!(title(&store, &review).as_deref(), Some("Team review"));
    let first = claim_one(&mut store);
    assert_eq!(first.work, Work::Update { target: review.clone(), changes: retitled("Team review") });
    take(&mut store, &first);
    take_next(&mut store);
    assert!(store.requests.is_empty());
    assert_eq!(store.event(&review).map(|row| row.location.clone()).as_deref(), Some("Room 4"));
}

#[test]
fn an_event_moved_back_from_where_it_was_refused_stays_with_nothing_left_to_ask() {
    let mut store = store();
    move_to(&mut store, id(WORK, "review"), TEAM, EventChanges::default());
    move_to(&mut store, id(TEAM, "review"), WORK, EventChanges::default());
    let call = claim_one(&mut store);
    refuse(&mut store, &call);
    assert!(store.requests.is_empty());
    assert_eq!(title(&store, &id(WORK, "review")).as_deref(), Some("review"));
}

#[test]
fn a_change_half_sent_is_taken_back_with_what_wasnt_dropped_and_what_was_reversed() {
    let mut store = store();
    let guest = EventChanges::between(
        &meeting("review"),
        &Event { attendees: vec![Attendee::new("ploy@example.com")], ..meeting("review") },
    );
    let change = move_to(&mut store, id(WORK, "review"), TEAM, guest);
    take_next(&mut store);
    assert_eq!(store.undo(&change, now() + HOLD), Ok(()), "no guest was invited yet");
    let waiting: Vec<Work> = store.requests.values().map(|request| request.work.clone()).collect();
    assert_eq!(waiting, [Work::Move { event: id(TEAM, "review"), to: WORK }]);
    assert_eq!(store.event(&id(WORK, "review")).map(|row| row.attendees.len()), Some(0));
}

#[test]
fn an_edit_that_went_with_the_event_it_changed_is_taken_back_there() {
    let mut store = store();
    create(&mut store, meeting("lunch"));
    let edit = update(&mut store, id(WORK, "lunch"), retitled("Team lunch"));
    let call = claim_one(&mut store);
    assert!(matches!(&call.work, Work::Create(event) if event.title == "Team lunch"), "{:?}", call.work);
    store.undo(&edit, now() + HOLD).unwrap();
    assert_eq!(title(&store, &id(WORK, "lunch")).as_deref(), Some("lunch"));
    assert_eq!(take(&mut store, &call), None);
    let mut asked = Vec::new();
    while !store.requests.is_empty() {
        let call = claim_one(&mut store);
        asked.push(call.work.clone());
        take(&mut store, &call);
    }
    let put_back = Work::Update { target: id(WORK, "lunch"), changes: retitled("lunch") };
    assert_eq!(asked.last(), Some(&put_back), "its service has the edit: {asked:?}");
    assert_eq!(title(&store, &id(WORK, "lunch")).as_deref(), Some("lunch"));
}

#[test]
fn an_instance_changed_before_its_series_was_made_otherwise_is_one_of_the_series_as_it_was() {
    let mut store = store();
    let every = |weeks: &str| {
        let rule: Rule = format!("FREQ=WEEKLY{weeks}").parse().unwrap();
        Recurrence::of(&rule)
    };
    let zoned = EventTime::timed(at("2026-12-07T09:00:00Z"), at("2026-12-07T10:00:00Z"), Some("UTC"));
    create(&mut store, Event { series: Series::Recurring(every("")), time: zoned, ..meeting("lunch") });
    let second = InstanceStart::At(at("2026-12-14T09:00:00Z"));
    let second = EventId { instance: Some(second), ..id(WORK, "lunch") };
    let intent = CalendarIntent::Update {
        occurrence: second.clone(),
        seen: None,
        scope: Scope::ThisEvent,
        changes: retitled("Alone"),
        notify: false,
    };
    store.apply(intent, now(), || 0).unwrap();
    update(&mut store, id(WORK, "lunch"), retitled("Team lunch"));
    let recurrence = Some(RecurrenceChange::Repeats(every(";INTERVAL=2")));
    update(&mut store, id(WORK, "lunch"), EventChanges { recurrence, ..EventChanges::default() });
    let call = claim_one(&mut store);
    let Work::Create(made) = &call.work else { panic!("{:?}", call.work) };
    assert_eq!((made.title.as_str(), &made.series), ("Team lunch", &Series::Recurring(every(""))));
    take(&mut store, &call);
    let call = claim_one(&mut store);
    assert_eq!(call.work, Work::Update { target: second, changes: retitled("Alone") }, "it is there to change");
}
