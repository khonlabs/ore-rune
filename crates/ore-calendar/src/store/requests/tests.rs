use jiff::{SignedDuration, Timestamp};
use ore_core::AccountId;

use crate::calendar::{AccessRole, Calendar, CalendarId};
use crate::change::{CalendarListChange, EventChanges};
use crate::event::{Attendee, Event, EventId, Kind, KindDetails, Person, Response, Series, Status};
use crate::recurrence::Recurrence;
use crate::request::{Answer, HOLD, MOST_TROUBLES, Outcome, RequestId, Setback, Work};
use crate::store::{CalendarList, CalendarStore, Call, EventPage, Listing};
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

fn later(seconds: i64) -> Timestamp {
    now() + SignedDuration::from_secs(seconds)
}

fn calendar(remote: &str, summary: &str) -> Calendar {
    Calendar { access: AccessRole::Owner, ..Calendar::new(CalendarId(0), ACCOUNT, remote, summary) }
}

fn meeting(calendar: CalendarId, remote: &str) -> Event {
    let time = EventTime::timed(at("2026-12-07T09:00:00Z"), at("2026-12-07T10:00:00Z"), None);
    Event {
        title: remote.to_owned(),
        etag: Some("1".to_owned()),
        updated: Some(at("2026-12-01T09:00:00Z")),
        ..Event::new(calendar, remote, time)
    }
}

/// A store with calendars `work` (1) and `team` (2), and on `work` the meetings `review` and
/// `lunch`.
fn store() -> CalendarStore {
    let mut store = CalendarStore::new();
    let list = vec![calendar("work@example.com", "Work"), calendar("team@example.com", "Team")];
    store.apply_calendar_list(ACCOUNT, CalendarList { calendars: list, complete: true, ..CalendarList::default() });
    let events = vec![meeting(WORK, "review"), meeting(WORK, "lunch")];
    store.apply_events(EventPage { calendar: WORK, events, removed: Vec::new(), listing: None });
    store.take_changes();
    store
}

fn id(calendar: CalendarId, event: &str) -> EventId {
    EventId { calendar, event: event.to_owned(), instance: None }
}

fn retitle(event: &str, title: &str) -> Work {
    let changes = EventChanges { title: Some(title.to_owned()), ..EventChanges::default() };
    Work::Update { target: id(WORK, event), changes }
}

fn title(store: &CalendarStore, id: &EventId) -> Option<String> {
    store.event(id).map(|row| row.title.clone())
}

/// Claims what is due at `when` and gives back the one call.
fn claim_one(store: &mut CalendarStore, when: Timestamp) -> Call {
    let mut calls = store.claim(ACCOUNT, when);
    assert_eq!(calls.len(), 1, "{calls:?}");
    calls.remove(0)
}

fn done_with(events: Vec<Event>) -> Outcome {
    Outcome::Done(Answer { events, ..Answer::default() })
}

#[test]
fn a_change_shows_at_once_and_its_service_is_asked_once_its_hold_is_over() {
    let mut store = store();
    let request = store.queue(retitle("review", "Design review"), false, now() + HOLD);
    assert_eq!(title(&store, &id(WORK, "review")).as_deref(), Some("Design review"));
    assert_eq!(store.requests_due(ACCOUNT), Some(now() + HOLD));
    assert!(store.claim(ACCOUNT, later(4)).is_empty(), "held");
    let call = claim_one(&mut store, later(5));
    assert_eq!((call.request, call.account, call.notify, call.reached), (request, ACCOUNT, false, false));
    assert_eq!(call.calendars.get(&WORK).map(String::as_str), Some("work@example.com"));
    assert_eq!(call.rows.len(), 1);
    assert_eq!(call.rows[0].title, "Design review");
    assert!(store.claim(ACCOUNT, later(60)).is_empty(), "handed out once");
    assert_eq!(store.requests_due(ACCOUNT), None, "its answer is awaited");
    let answered = Event { title: "Design review".to_owned(), etag: Some("2".to_owned()), ..meeting(WORK, "review") };
    assert_eq!(store.answer(&call, done_with(vec![answered.clone()]), later(6)), None);
    assert!(store.request(request).is_none());
    assert_eq!(store.event(&id(WORK, "review")).map(|row| (**row).clone()), Some(answered.clone()));
    let changes = store.take_changes();
    assert_eq!(changes.requests, [(request, None)]);
    assert!(changes.events.iter().any(|(event, row)| *event == id(WORK, "review") && row.is_some()));
}

#[test]
fn a_newer_copy_from_the_service_shows_with_the_change_on_its_way_still_made_over_it() {
    let mut store = store();
    store.queue(retitle("review", "Design review"), false, now() + HOLD);
    let moved_room = Event { location: "Room 4".to_owned(), etag: Some("2".to_owned()), ..meeting(WORK, "review") };
    store.apply_events(EventPage { calendar: WORK, events: vec![moved_room], removed: Vec::new(), listing: None });
    let shown = store.event(&id(WORK, "review")).unwrap();
    assert_eq!((shown.title.as_str(), shown.location.as_str()), ("Design review", "Room 4"));
}

#[test]
fn changes_to_one_event_go_one_at_a_time_in_the_order_they_were_made() {
    let mut store = store();
    let first = store.queue(retitle("review", "Design review"), false, now() + HOLD);
    let second = store.queue(retitle("review", "Design review (v2)"), false, now() + HOLD);
    let other = store.queue(retitle("lunch", "Team lunch"), false, now() + HOLD);
    assert_eq!(title(&store, &id(WORK, "review")).as_deref(), Some("Design review (v2)"));
    let calls = store.claim(ACCOUNT, later(5));
    assert_eq!(calls.iter().map(|call| call.request).collect::<Vec<_>>(), [first, other]);
    assert!(store.claim(ACCOUNT, later(6)).is_empty());
    store.answer(&calls[0], done_with(Vec::new()), later(6));
    let call = claim_one(&mut store, later(7));
    assert_eq!(call.request, second);
    assert_eq!(call.rows[0].title, "Design review (v2)", "made over the service's copy with the first done");
}

#[test]
fn a_service_out_of_reach_is_asked_again_later_each_time_and_at_once_when_it_is_back() {
    let mut store = store();
    let request = store.queue(retitle("review", "Design review"), false, now() + HOLD);
    let call = claim_one(&mut store, later(5));
    assert_eq!(store.answer(&call, Outcome::Unreachable, later(5)), None);
    assert_eq!(store.requests_due(ACCOUNT), Some(later(20)));
    assert_eq!(title(&store, &id(WORK, "review")).as_deref(), Some("Design review"), "still shown");
    store.hurry(ACCOUNT, later(8));
    assert_eq!(store.requests_due(ACCOUNT), Some(later(8)));
    let again = claim_one(&mut store, later(8));
    assert_eq!((again.request, again.reached), (request, true));
}

#[test]
fn an_edit_refused_is_kept_shown_until_tried_again_or_let_go() {
    let mut store = store();
    let edit = store.queue(retitle("review", "Design review"), false, now() + HOLD);
    let mut when = later(5);
    let mut setback = None;
    for _ in 0..MOST_TROUBLES {
        let call = claim_one(&mut store, when);
        assert_eq!(call.request, edit);
        setback = store.answer(&call, Outcome::Trouble("busy".to_owned()), when);
        when += SignedDuration::from_hours(1);
    }
    assert_eq!(setback, Some(Setback::NotSaved { request: edit, reason: "busy".to_owned() }));
    assert_eq!(store.failed_requests().map(|request| request.id).collect::<Vec<_>>(), [edit]);
    assert_eq!(title(&store, &id(WORK, "review")).as_deref(), Some("Design review"));
    assert!(store.claim(ACCOUNT, when).is_empty(), "not asked again by itself");
    assert!(store.retry(edit, when));
    let call = claim_one(&mut store, when);
    assert_eq!(call.request, edit);
    assert!(!store.retry(edit, when), "only what failed is tried again");
    assert!(!store.discard(edit), "or let go");
    let refused = store.answer(&call, Outcome::Refused("Forbidden".to_owned()), when);
    assert_eq!(refused, Some(Setback::NotSaved { request: edit, reason: "Forbidden".to_owned() }));
    assert!(store.discard(edit));
    assert!(store.failed_requests().next().is_none());
    assert_eq!(title(&store, &id(WORK, "review")).as_deref(), Some("review"));
}

#[test]
fn a_change_is_held_for_the_person_to_take_back_until_its_hold_is_over_or_ore_closes() {
    let mut store = store();
    store.queue(retitle("review", "Design review"), false, now() + HOLD);
    let tried = claim_one(&mut store, later(5));
    store.answer(&tried, Outcome::Unreachable, later(5));
    let held = store.queue(retitle("lunch", "Team lunch"), true, later(6) + HOLD);

    store.hurry(ACCOUNT, later(6));
    assert_eq!(claim_one(&mut store, later(6)).request, tried.request, "only what waits for a later try is hurried");
    store.answer(&tried, Outcome::Unreachable, later(6));

    store.end_hold(later(7));
    assert!(store.awaits_answer(ACCOUNT, later(7)));
    assert_eq!(claim_one(&mut store, later(7)).request, held, "what was out of reach keeps its wait");
    assert!(store.awaits_answer(ACCOUNT, later(7)), "asked, and not answered yet");
    store.lose_answers(ACCOUNT, later(7));
    assert!(!store.awaits_answer(ACCOUNT, later(7)), "both wait for a later try");
}

#[test]
fn a_deletion_refused_is_let_go_and_the_event_shows_again() {
    let mut store = store();
    let target = id(WORK, "review");
    store.queue(Work::Delete { target: target.clone() }, false, now() + HOLD);
    assert!(store.event(&target).is_none() && store.occurrence(&target).is_none());
    let call = claim_one(&mut store, later(5));
    let setback = store.answer(&call, Outcome::Refused("Forbidden".to_owned()), later(5));
    assert_eq!(
        setback,
        Some(Setback::Refused {
            request: call.request,
            work: Box::new(call.work.clone()),
            reason: "Forbidden".to_owned()
        })
    );
    assert_eq!(store.event(&target).map(|row| row.status), Some(Status::Confirmed));
    assert!(store.failed_requests().next().is_none());
}

#[test]
fn a_deletion_done_takes_the_event_out_even_when_it_was_already_gone() {
    for outcome in [done_with(Vec::new()), Outcome::Gone] {
        let mut store = store();
        let target = id(WORK, "review");
        store.queue(Work::Delete { target: target.clone() }, true, now() + HOLD);
        let call = claim_one(&mut store, later(5));
        assert_eq!(store.answer(&call, outcome, later(5)), None);
        assert!(store.event(&target).is_none());
        let changes = store.take_changes();
        assert!(changes.events.contains(&(target, None)), "the service's copy went too");
    }
}

#[test]
fn a_change_to_an_event_deleted_elsewhere_goes_with_the_event() {
    let mut store = store();
    store.queue(retitle("review", "Design review"), false, now() + HOLD);
    let call = claim_one(&mut store, later(5));
    assert_eq!(store.answer(&call, Outcome::Gone, later(5)), Some(Setback::DeletedElsewhere { request: call.request }));
    assert!(store.event(&id(WORK, "review")).is_none());
    assert!(store.request(call.request).is_none());
}

#[test]
fn an_event_of_a_kind_its_account_cant_have_is_kept_and_the_kind_not_offered_again() {
    let mut store = store();
    let away = Event { kind: Kind::OutOfOffice(KindDetails::default()), ..meeting(WORK, "away") };
    let request = store.queue(Work::Create(away), false, now() + HOLD);
    let call = claim_one(&mut store, later(5));
    let setback = store.answer(&call, Outcome::Refused("Bad request".to_owned()), later(5));
    let kind = "outOfOffice".to_owned();
    assert_eq!(
        setback,
        Some(Setback::UnsupportedKind { request, kind: kind.clone(), reason: "Bad request".to_owned() })
    );
    assert!(store.account(ACCOUNT).is_some_and(|account| account.unsupported.contains(&kind)));
    assert!(store.event(&id(WORK, "away")).is_some(), "kept, for Try Again or Discard");
}

#[test]
fn a_change_is_taken_back_before_its_service_hears_of_it_and_only_then() {
    let mut store = store();
    let edit = store.queue(retitle("review", "Design review"), false, now() + HOLD);
    assert!(store.cancel(&[edit]));
    assert_eq!(title(&store, &id(WORK, "review")).as_deref(), Some("review"));
    assert!(store.claim(ACCOUNT, later(5)).is_empty());
    assert_eq!(store.take_changes().requests, [(edit, None)]);

    let asked = store.queue(retitle("review", "Design review"), false, now() + HOLD);
    claim_one(&mut store, later(5));
    assert!(!store.cancel(&[asked]), "its service may have it already");
    assert_eq!(title(&store, &id(WORK, "review")).as_deref(), Some("Design review"));
}

#[test]
fn a_change_another_waits_on_is_taken_back_only_with_it() {
    let mut store = store();
    let first = store.queue(retitle("review", "Design review"), false, now() + HOLD);
    let second = store.queue(Work::Delete { target: id(WORK, "review") }, false, now() + HOLD);
    assert!(!store.cancel(&[first]));
    assert!(store.cancel(&[first, second]));
    assert_eq!(title(&store, &id(WORK, "review")).as_deref(), Some("review"));
    assert_eq!(store.event(&id(WORK, "review")).map(|row| row.status), Some(Status::Confirmed));
}

#[test]
fn a_later_answer_to_an_invitation_takes_the_place_of_one_not_sent_yet() {
    let mut store = store();
    let invited = Event {
        attendees: vec![Attendee { is_self: true, ..Attendee::new("me@example.com") }],
        organizer: Some(Person { email: Some("ploy@example.com".to_owned()), ..Person::default() }),
        ..meeting(TEAM, "offsite")
    };
    store.apply_events(EventPage { calendar: TEAM, events: vec![invited], removed: Vec::new(), listing: None });
    let target = id(TEAM, "offsite");
    let respond = |response| Work::Respond { target: target.clone(), response, comment: None };
    let maybe = store.queue(respond(Response::Tentative), false, now() + HOLD);
    let yes = store.queue(respond(Response::Accepted), false, later(2) + HOLD);
    assert!(store.request(maybe).is_none());
    assert_eq!(store.event(&target).and_then(|row| row.my_response()), Some(Response::Accepted));
    let call = claim_one(&mut store, later(7));
    assert_eq!(call.request, yes);
    let no = store.queue(respond(Response::Declined), false, later(8) + HOLD);
    assert!(store.request(yes).is_some(), "already asked: both go, in order");
    assert_eq!(store.event(&target).and_then(|row| row.my_response()), Some(Response::Declined));
    assert!(store.request(no).is_some());
}

#[test]
fn a_calendar_hidden_here_hides_at_once_and_its_service_keeps_it_so() {
    let mut store = store();
    let hide = |selected| Work::ChangeCalendar { calendar: WORK, change: CalendarListChange::Selected(selected) };
    let first = store.queue(hide(true), false, now() + HOLD);
    let second = store.queue(hide(false), false, now() + HOLD);
    assert!(store.request(first).is_none(), "the later choice replaces the earlier");
    assert_eq!(store.calendar(WORK).map(|calendar| calendar.selected), Some(false));
    let call = claim_one(&mut store, later(5));
    assert_eq!(call.request, second);
    store.answer(&call, done_with(Vec::new()), later(5));
    assert_eq!(store.calendar(WORK).map(|calendar| calendar.selected), Some(false));
    let listed = store.take_changes().calendars;
    assert!(listed.iter().any(|(id, kept)| *id == WORK && kept.as_ref().is_some_and(|k| !k.calendar.selected)));
}

#[test]
fn an_event_moved_shows_on_its_new_calendar_and_its_service_is_told_both() {
    let mut store = store();
    store.queue(Work::Move { event: id(WORK, "lunch"), to: TEAM }, false, now() + HOLD);
    assert!(store.event(&id(WORK, "lunch")).is_none());
    assert_eq!(store.event(&id(TEAM, "lunch")).map(|row| row.calendar), Some(TEAM));
    let call = claim_one(&mut store, later(5));
    assert_eq!(
        call.calendars.values().map(String::as_str).collect::<Vec<_>>(),
        ["work@example.com", "team@example.com"]
    );
    let moved = Event { etag: Some("2".to_owned()), ..meeting(TEAM, "lunch") };
    store.answer(&call, done_with(vec![moved]), later(5));
    assert!(store.event(&id(WORK, "lunch")).is_none());
    assert_eq!(store.event(&id(TEAM, "lunch")).and_then(|row| row.etag.clone()).as_deref(), Some("2"));
    let changes = store.take_changes();
    assert!(changes.events.contains(&(id(WORK, "lunch"), None)));
}

#[test]
fn only_the_accounts_own_requests_are_handed_out_and_answers_to_dropped_ones_are_let_be() {
    let mut store = store();
    let other = AccountId(2);
    let list = vec![Calendar { account: other, ..calendar("home@example.com", "Home") }];
    store.apply_calendar_list(other, CalendarList { calendars: list, complete: true, ..CalendarList::default() });
    let home = store.calendar_named(other, "home@example.com").map(|calendar| calendar.id).unwrap();
    store.queue(Work::Create(meeting(home, "dinner")), false, now() + HOLD);
    store.queue(retitle("review", "Design review"), false, now() + HOLD);
    let call = claim_one(&mut store, later(5));
    assert_eq!(call.work, retitle("review", "Design review"));
    assert_eq!(store.claim(other, later(5)).len(), 1);
    store.remove_account(ACCOUNT);
    assert_eq!(store.answer(&call, Outcome::Refused("late".to_owned()), later(6)), None);
    assert!(store.request(RequestId(2)).is_none());
}

#[test]
fn a_calendar_on_its_way_off_its_list_goes_with_its_events_and_comes_back_when_refused() {
    let mut store = store();
    store.queue(Work::Unsubscribe { calendar: WORK }, false, now() + HOLD);
    assert!(store.calendar(WORK).is_none() && store.calendars().iter().all(|calendar| calendar.id != WORK));
    assert!(store.event(&id(WORK, "review")).is_none() && store.occurrence(&id(WORK, "review")).is_none());
    assert!(store.listing(WORK).is_some(), "still listed by its service");

    let call = claim_one(&mut store, later(5));
    assert_eq!(call.calendars.get(&WORK).map(String::as_str), Some("work@example.com"));
    let refused = store.answer(&call, Outcome::Refused("Forbidden".to_owned()), later(6));
    let work = Box::new(Work::Unsubscribe { calendar: WORK });
    assert_eq!(refused, Some(Setback::Refused { request: call.request, work, reason: "Forbidden".to_owned() }));
    assert_eq!(store.calendar(WORK).map(|calendar| calendar.title()), Some("Work"));
    assert_eq!(title(&store, &id(WORK, "review")).as_deref(), Some("review"));
}

#[test]
fn a_calendar_taken_off_its_list_goes_with_its_events_and_the_changes_on_their_way_to_it() {
    for outcome in [Outcome::Done(Answer::default()), Outcome::Gone] {
        let mut store = store();
        let retitled = store.queue(retitle("review", "Design review"), false, now() + HOLD);
        store.queue(Work::Unsubscribe { calendar: WORK }, false, now() + HOLD);
        store.take_changes();
        let calls = store.claim(ACCOUNT, later(5));
        let call = calls.iter().find(|call| matches!(call.work, Work::Unsubscribe { .. })).unwrap();
        assert_eq!(store.answer(call, outcome, later(6)), None, "already off the list is as good");
        assert!(store.listing(WORK).is_none() && store.request(retitled).is_none());
        let changes = store.take_changes();
        assert_eq!(changes.calendars, [(WORK, None)]);
        assert!(changes.events.iter().all(|(event, row)| event.calendar == WORK && row.is_none()));
        assert_eq!(changes.events.len(), 2);
        assert_eq!(store.calendar(TEAM).map(|calendar| calendar.title()), Some("Team"));
    }
}

#[test]
fn an_event_made_while_its_calendar_is_read_again_stays_when_the_reading_ends() {
    let copy = Event { etag: Some("2".to_owned()), ..meeting(WORK, "standup") };
    for answer in [done_with(vec![copy]), done_with(Vec::new())] {
        let mut store = store();
        store.begin_rereading(WORK, now() - SignedDuration::from_hours(24 * 365));
        let listed = vec![meeting(WORK, "review")];
        store.apply_events(EventPage { calendar: WORK, events: listed, removed: Vec::new(), listing: None });
        store.queue(Work::Create(meeting(WORK, "standup")), false, now() + HOLD);
        let call = claim_one(&mut store, later(5));
        assert_eq!(store.answer(&call, answer, later(6)), None);

        let rest = vec![meeting(WORK, "lunch")];
        let listing = Some(Listing::Read { token: "t".to_owned() });
        store.apply_events(EventPage { calendar: WORK, events: rest, removed: Vec::new(), listing });
        assert_eq!(title(&store, &id(WORK, "standup")).as_deref(), Some("standup"), "listed before it was made");
        assert!(store.event(&id(WORK, "review")).is_some() && store.event(&id(WORK, "lunch")).is_some());
    }
}

#[test]
fn a_series_gone_when_its_calendar_is_read_again_goes_though_an_instance_of_it_was_to_be_changed() {
    let series = Event {
        series: Series::Recurring(Recurrence { lines: vec!["RRULE:FREQ=WEEKLY".to_owned()] }),
        ..meeting(WORK, "standup")
    };
    let instance = EventId { instance: Some(series.time.instance_start()), ..id(WORK, "standup") };
    let answer = Work::Respond { target: instance.clone(), response: Response::Accepted, comment: None };
    for work in [answer, Work::Delete { target: instance }] {
        let mut store = store();
        store.apply_events(EventPage {
            calendar: WORK,
            events: vec![series.clone()],
            removed: Vec::new(),
            listing: None,
        });
        store.begin_rereading(WORK, now() - SignedDuration::from_hours(24 * 365));
        store.queue(work, false, now() + HOLD);
        let call = claim_one(&mut store, later(5));
        store.answer(&call, Outcome::Gone, later(6));

        let listing = Some(Listing::Read { token: "t".to_owned() });
        let events = vec![meeting(WORK, "review")];
        store.apply_events(EventPage { calendar: WORK, events, removed: Vec::new(), listing });
        assert!(store.event(&id(WORK, "standup")).is_none(), "its service has it no more: {:?}", call.work);
    }
}

#[test]
fn what_was_asked_of_a_service_whose_answer_is_lost_is_asked_again_later() {
    let mut store = store();
    let request = store.queue(retitle("review", "Design review"), false, now() + HOLD);
    let held = store.queue(retitle("lunch", "Team lunch"), false, later(60));
    claim_one(&mut store, later(5));
    store.take_changes();

    store.lose_answers(ACCOUNT, later(6));
    assert_eq!(store.take_changes().requests.len(), 1, "the one asked alone: {held:?} waits as it was");
    let due = store.requests_due(ACCOUNT).expect("to be asked again");
    assert!(due > later(6) && due < later(60), "{due}");
    assert_eq!(title(&store, &id(WORK, "review")).as_deref(), Some("Design review"), "still shown");

    let call = claim_one(&mut store, due);
    assert_eq!((call.request, call.reached), (request, true), "its service looks first for what it did");
}

#[test]
fn an_edit_refused_is_found_by_the_occurrence_it_changes_and_a_series_by_each_of_its_own() {
    let mut store = store();
    let daily = Series::Recurring(Recurrence { lines: vec!["RRULE:FREQ=DAILY".to_owned()] });
    let events = vec![Event { series: daily, ..meeting(WORK, "standup") }];
    store.apply_events(EventPage { calendar: WORK, events, removed: Vec::new(), listing: None });
    let of = |instance: Option<&str>| {
        let instance = instance.map(|start| InstanceStart::At(at(start)));
        EventId { instance, ..id(WORK, "standup") }
    };
    let (monday, tuesday) = (of(Some("2026-12-07T09:00:00Z")), of(Some("2026-12-08T09:00:00Z")));
    let refuse = |store: &mut CalendarStore, target: EventId| {
        let changes = EventChanges { title: Some("Sprint".to_owned()), ..EventChanges::default() };
        let edit = store.queue(Work::Update { target, changes }, false, now());
        let call = claim_one(store, now());
        store.answer(&call, Outcome::Refused("Forbidden".to_owned()), now());
        edit
    };
    let one = refuse(&mut store, monday.clone());
    assert_eq!(store.unsaved(&monday), Some((one, "Forbidden")));
    assert_eq!((store.unsaved(&tuesday), store.unsaved(&id(WORK, "lunch"))), (None, None));
    store.discard(one);
    assert_eq!(store.unsaved(&monday), None);
    let all = refuse(&mut store, of(None));
    assert_eq!(store.unsaved(&tuesday), Some((all, "Forbidden")), "changed with its series");
}
