use jiff::Timestamp;
use jiff::tz::TimeZone;
use ore_calendar::busy::{BusyQuery, FreeBusy};
use ore_calendar::change::EventChanges;
use ore_calendar::event::{Availability, Conference, ConferenceStatus};
use ore_calendar::intent::new_event;
use ore_calendar::request::{HOLD, RequestId, Setback, Work};
use ore_calendar::store::{Call, Listing};
use ore_calendar::sync::State;
use ore_calendar::{
    AccessRole, Calendar, CalendarId, CalendarIntent, CalendarStore, Event, EventId, EventTime, Recurrence, Rule,
    Scope, Series, Status, Window,
};
use ore_core::sync::FULL_PASS_EVERY;
use ore_core::{AccountId, ServerError};

use super::{DemoCalendar, NO_CALENDAR, meet};
use crate::calendar::{CalendarSession, Job, Syncing, run};
use crate::{Kept, Turn};

const ACCOUNT: AccountId = AccountId(1);
const MINE: &str = "nok@demo.example";
const TEAM: &str = "team@demo.example";

fn at(text: &str) -> Timestamp {
    text.parse().unwrap()
}

fn now() -> Timestamp {
    at("2026-12-06T03:00:00Z")
}

fn timed(id: &str, start: &str, end: &str) -> Event {
    let mut event = Event::new(CalendarId::default(), id, EventTime::timed(at(start), at(end), None));
    event.title = id.to_owned();
    event
}

/// The account's own calendar and its team's, both shown. Its own holds a review this week, an
/// offsite in March and a kickoff from before the year sync keeps; the team's, a weekly standup
/// since last week.
fn service() -> DemoCalendar {
    let mut mine = Calendar::new(CalendarId::default(), ACCOUNT, MINE, MINE);
    mine.primary = true;
    mine.access = AccessRole::Owner;
    mine.conference_types = vec![Conference::GOOGLE_MEET.to_owned()];
    let mut team = Calendar::new(CalendarId::default(), ACCOUNT, TEAM, "Team");
    team.access = AccessRole::Writer;
    let service = DemoCalendar::new(vec![mine, team], now);
    service.put(MINE, timed("review", "2026-12-08T02:00:00Z", "2026-12-08T03:00:00Z"));
    service.put(MINE, timed("offsite", "2027-03-01T02:00:00Z", "2027-03-01T09:00:00Z"));
    service.put(MINE, timed("kickoff", "2024-11-01T02:00:00Z", "2024-11-01T03:00:00Z"));
    let mut standup = timed("standup", "2026-11-30T02:30:00Z", "2026-11-30T02:45:00Z");
    standup.series = Series::Recurring(Recurrence::of(&"FREQ=WEEKLY".parse::<Rule>().unwrap()));
    service.put(TEAM, standup);
    service
}

/// Does each job `job` leads to through `service` at `now`, until there is none: the changes that
/// didn't go through.
fn drive(
    syncing: &mut Syncing,
    store: &mut CalendarStore,
    service: &DemoCalendar,
    job: Option<Job>,
    now: Timestamp,
) -> Vec<Setback> {
    let mut session = service.session();
    let (mut job, mut setbacks) = (job, Vec::new());
    while let Some(next) = job {
        let Turn { job: after, news: more } = syncing.finished(store, run(&mut session, next), now);
        setbacks.extend(more);
        job = after;
    }
    setbacks
}

/// The account synced once with `service`, at `now()`.
fn synced(service: &DemoCalendar) -> (Syncing, CalendarStore) {
    let mut syncing = Syncing::new(ACCOUNT, now());
    let mut store = CalendarStore::new();
    let job = syncing.wake(&mut store, now());
    drive(&mut syncing, &mut store, service, job, now());
    (syncing, store)
}

/// A full pass at `at`, with whatever came due by then.
fn pass(syncing: &mut Syncing, store: &mut CalendarStore, service: &DemoCalendar, at: Timestamp) -> Vec<Setback> {
    let job = syncing.wake(store, at);
    drive(syncing, store, service, job, at)
}

fn id_of(store: &CalendarStore, remote: &str) -> CalendarId {
    store.calendars().into_iter().find(|calendar| calendar.remote == remote).unwrap().id
}

/// The titles of what `calendar` shows in the store, each occurrence once, in order.
fn shown(store: &CalendarStore, calendar: &str) -> Vec<String> {
    let id = id_of(store, calendar);
    let window = Window::new(at("2020-01-01T00:00:00Z"), at("2026-12-20T00:00:00Z"));
    let mut titles: Vec<String> = store
        .occurrences(window, &TimeZone::UTC)
        .into_iter()
        .filter(|occurrence| occurrence.event.calendar == id)
        .map(|occurrence| occurrence.event.title.clone())
        .collect();
    titles.dedup();
    titles
}

/// The standup on the 14th, as the store names it.
fn standup_on_the_14th(store: &CalendarStore) -> EventId {
    let window = Window::new(at("2026-12-14T00:00:00Z"), at("2026-12-15T00:00:00Z"));
    store.occurrences(window, &TimeZone::UTC).iter().find(|o| o.event.title == "standup").unwrap().id()
}

#[test]
fn a_first_sync_shows_each_calendar_then_reads_on_from_where_it_got() {
    let service = service();
    let (mut syncing, mut store) = synced(&service);
    assert_eq!(shown(&store, MINE), ["review"], "the kickoff is from before the year kept; the offsite is later");
    assert!(store.event(&EventId { calendar: id_of(&store, MINE), event: "offsite".into(), instance: None }).is_some());
    assert!(shown(&store, TEAM).iter().all(|title| title == "standup"));
    assert!(matches!(store.listing(id_of(&store, MINE)), Some(Listing::Read { .. })));
    assert!(matches!(syncing.state(), State::Resting { .. }), "{:?}", syncing.state());

    // Changed elsewhere: a lunch made, the review deleted.
    service.put(MINE, timed("lunch", "2026-12-09T05:00:00Z", "2026-12-09T06:00:00Z"));
    service.delete(MINE, "review");
    assert!(pass(&mut syncing, &mut store, &service, now() + FULL_PASS_EVERY).is_empty());
    assert_eq!(shown(&store, MINE), ["lunch"]);
}

#[test]
fn an_event_made_here_reaches_the_service_with_its_call_and_comes_back_as_its_copy() {
    let service = service();
    let (mut syncing, mut store) = synced(&service);
    let calendar = store.calendar(id_of(&store, MINE)).unwrap().clone();
    let time = EventTime::timed(at("2026-12-10T07:00:00Z"), at("2026-12-10T08:00:00Z"), None);
    let mut event = new_event(&calendar, time, &mut || 5);
    event.title = "Planning".to_owned();
    event.conference = Some(Box::new(Conference::new_google_meet("call-1")));
    let id = event.id();
    store.apply(CalendarIntent::Create { event: Box::new(event), notify: false }, now(), || 7).unwrap();

    assert!(pass(&mut syncing, &mut store, &service, now() + HOLD).is_empty());
    let kept = service.event(MINE, &id.event).expect("on the service");
    let call = kept.conference.clone().unwrap();
    assert_eq!(call.status, Some(ConferenceStatus::Made));
    assert_eq!(call, Box::new(meet("call-1")), "the same call for every ask under its request id");
    let here = store.event(&id).unwrap();
    assert_eq!((here.etag.clone(), here.conference.clone()), (kept.etag, Some(call)), "the service's copy");
}

#[test]
fn a_change_to_an_event_deleted_elsewhere_is_let_go() {
    let service = service();
    let (mut syncing, mut store) = synced(&service);
    let review = EventId { calendar: id_of(&store, MINE), event: "review".into(), instance: None };
    let changes = EventChanges { title: Some("Design review".to_owned()), ..EventChanges::default() };
    let intent = CalendarIntent::Update {
        occurrence: review.clone(),
        seen: None,
        scope: Scope::AllEvents,
        changes,
        notify: false,
    };
    store.apply(intent, now(), || 7).unwrap();
    service.delete(MINE, "review");

    let setbacks = pass(&mut syncing, &mut store, &service, now() + HOLD);
    assert!(matches!(setbacks[..], [Setback::DeletedElsewhere { .. }]), "{setbacks:?}");
    assert!(store.event(&review).is_none());
}

#[test]
fn a_calendar_taken_off_the_list_here_stays_off_it() {
    let service = service();
    let (mut syncing, mut store) = synced(&service);
    let team = id_of(&store, TEAM);
    store.apply(CalendarIntent::RemoveCalendar { calendar: team }, now(), || 7).unwrap();
    assert!(store.calendar(team).is_none(), "gone at once");

    assert!(pass(&mut syncing, &mut store, &service, now() + HOLD).is_empty());
    assert!(store.listing(team).is_none());
    assert!(pass(&mut syncing, &mut store, &service, now() + FULL_PASS_EVERY).is_empty());
    let remotes: Vec<String> = store.calendars().into_iter().map(|calendar| calendar.remote.clone()).collect();
    assert_eq!(remotes, [MINE], "the service lists it no more");

    let job = syncing.add(&mut store, "Team@Demo.Example".to_owned(), now() + FULL_PASS_EVERY);
    drive(&mut syncing, &mut store, &service, job, now() + FULL_PASS_EVERY);
    let team = id_of(&store, TEAM);
    assert_eq!(syncing.take_added(), [("Team@Demo.Example".to_owned(), Ok(team))], "added back by its id");
    assert_eq!(shown(&store, TEAM), ["standup"]);
}

#[test]
fn a_calendar_shared_with_the_account_is_added_by_its_id_and_any_other_is_refused() {
    let lunch = Calendar::new(CalendarId::default(), ACCOUNT, "lunch@demo.example", "Lunch Club");
    let service = service().with_shared(vec![Calendar { selected: false, hidden: true, ..lunch }]);
    service.put("lunch@demo.example", timed("noodles", "2026-12-09T05:00:00Z", "2026-12-09T06:00:00Z"));
    let (mut syncing, mut store) = synced(&service);
    assert_eq!(store.calendars().len(), 2, "not on the list until added");

    let job = syncing.add(&mut store, "lunch@demo.example".to_owned(), now());
    drive(&mut syncing, &mut store, &service, job, now());
    let lunch = id_of(&store, "lunch@demo.example");
    assert!(store.calendar(lunch).is_some_and(|calendar| calendar.selected && !calendar.hidden), "shown");
    assert_eq!(shown(&store, "lunch@demo.example"), ["noodles"]);

    let job = syncing.add(&mut store, "nobody@demo.example".to_owned(), now());
    drive(&mut syncing, &mut store, &service, job, now());
    let added = syncing.take_added();
    let refused = ServerError::Refused(crate::calendar::NOT_FOUND.to_owned());
    assert_eq!(added, [("lunch@demo.example".to_owned(), Ok(lunch)), ("nobody@demo.example".to_owned(), Err(refused))]);
}

#[test]
fn an_event_moved_leaves_its_calendar_for_the_other() {
    let service = service();
    let (mut syncing, mut store) = synced(&service);
    let review = EventId { calendar: id_of(&store, MINE), event: "review".into(), instance: None };
    let to = id_of(&store, TEAM);
    let intent =
        CalendarIntent::Move { occurrence: review, seen: None, to, changes: EventChanges::default(), notify: false };
    store.apply(intent, now(), || 7).unwrap();

    assert!(pass(&mut syncing, &mut store, &service, now() + HOLD).is_empty());
    assert!(service.event(MINE, "review").is_none());
    assert!(service.event(TEAM, "review").is_some());
    assert!(pass(&mut syncing, &mut store, &service, now() + HOLD + FULL_PASS_EVERY).is_empty());
    assert!(!shown(&store, MINE).contains(&"review".to_owned()));
    assert!(shown(&store, TEAM).contains(&"review".to_owned()));
}

/// The changes that make an event `title`.
fn retitled(title: &str) -> EventChanges {
    EventChanges { title: Some(title.to_owned()), ..EventChanges::default() }
}

#[test]
fn a_change_leaves_what_another_device_changed_of_the_event_meanwhile() {
    let service = service();
    let (mut syncing, mut store) = synced(&service);
    let review = EventId { calendar: id_of(&store, MINE), event: "review".into(), instance: None };
    let changes = retitled("Design review");
    let intent = CalendarIntent::Update {
        occurrence: review.clone(),
        seen: None,
        scope: Scope::AllEvents,
        changes,
        notify: false,
    };
    store.apply(intent, now(), || 7).unwrap();
    let moved = Event { location: "Room 4B".to_owned(), ..service.event(MINE, "review").unwrap() };
    service.put(MINE, moved);

    assert!(pass(&mut syncing, &mut store, &service, now() + HOLD).is_empty());
    let kept = service.event(MINE, "review").unwrap();
    assert_eq!((kept.title.as_str(), kept.location.as_str()), ("Design review", "Room 4B"));
    assert_eq!(store.event(&review).map(|event| event.location.clone()), Some("Room 4B".to_owned()));
}

#[test]
fn an_event_isnt_put_on_a_calendar_that_is_gone_and_stays_where_it_was() {
    let service = service();
    let (mut syncing, mut store) = synced(&service);
    let team = store.calendar(id_of(&store, TEAM)).unwrap().clone();
    let review = EventId { calendar: id_of(&store, MINE), event: "review".into(), instance: None };
    let moving = CalendarIntent::Move {
        occurrence: review,
        seen: None,
        to: team.id,
        changes: EventChanges::default(),
        notify: false,
    };
    store.apply(moving, now(), || 7).unwrap();
    let time = EventTime::timed(at("2026-12-10T07:00:00Z"), at("2026-12-10T08:00:00Z"), None);
    let making = new_event(&team, time, &mut || 5);
    store.apply(CalendarIntent::Create { event: Box::new(making), notify: false }, now(), || 8).unwrap();
    service.list(vec![store.calendar(id_of(&store, MINE)).unwrap().clone()]);

    let setbacks = pass(&mut syncing, &mut store, &service, now() + HOLD);
    let refused = |setback: &Setback| match setback {
        Setback::Refused { reason, .. } | Setback::NotSaved { reason, .. } => reason == NO_CALENDAR,
        Setback::DeletedElsewhere { .. } | Setback::UnsupportedKind { .. } => false,
    };
    assert!(setbacks.len() == 2 && setbacks.iter().all(refused), "{setbacks:?}");
    assert!(service.event(MINE, "review").is_some());
    assert_eq!(shown(&store, MINE), ["review"]);
}

#[test]
fn an_instance_its_series_no_longer_makes_goes_by_its_own_id() {
    let service = service();
    let (mut syncing, mut store) = synced(&service);
    let instance = standup_on_the_14th(&store);
    let changes = retitled("Standup with Ploy");
    let intent = CalendarIntent::Update {
        occurrence: instance.clone(),
        seen: None,
        scope: Scope::ThisEvent,
        changes,
        notify: false,
    };
    store.apply(intent, now(), || 7).unwrap();
    assert!(pass(&mut syncing, &mut store, &service, now() + HOLD).is_empty());
    assert_eq!(service.event(TEAM, "standup_20261214T023000Z").unwrap().title, "Standup with Ploy");

    // Another device has the series start an hour later.
    let later = EventTime::timed(at("2026-11-30T03:30:00Z"), at("2026-11-30T03:45:00Z"), None);
    let mut elsewhere = service.session();
    let whole = instance.whole();
    let work =
        Work::Update { target: whole.clone(), changes: EventChanges { time: Some(later), ..EventChanges::default() } };
    let answer = elsewhere.perform(&call(work, &store)).unwrap();
    let gone = EventId { event: "standup_20261214T023000Z".into(), ..whole };
    assert_eq!(answer.removed, [gone]);
    assert!(service.event(TEAM, "standup_20261214T023000Z").is_none());
    assert!(pass(&mut syncing, &mut store, &service, now() + HOLD + FULL_PASS_EVERY).is_empty());
    assert_eq!(shown(&store, TEAM), ["standup"], "every device hears of it");
}

#[test]
fn an_event_deleted_is_put_back_with_what_another_device_changed_of_it() {
    let service = service();
    let (mut syncing, mut store) = synced(&service);
    let review = EventId { calendar: id_of(&store, MINE), event: "review".into(), instance: None };
    let intent = CalendarIntent::Delete { occurrence: review.clone(), scope: Scope::AllEvents, notify: false };
    let deleted = store.apply(intent, now(), || 7).unwrap();
    service.put(MINE, Event { location: "Room 4B".to_owned(), ..service.event(MINE, "review").unwrap() });
    assert!(pass(&mut syncing, &mut store, &service, now() + HOLD).is_empty());
    assert!(service.event(MINE, "review").is_none());

    store.undo(&deleted, now() + HOLD).unwrap();
    assert!(pass(&mut syncing, &mut store, &service, now() + HOLD).is_empty());
    assert_eq!(service.event(MINE, "review").map(|event| event.location), Some("Room 4B".to_owned()));
}

/// `work` on the calendars of `store`, as another device's Ore asks for it.
fn call(work: Work, store: &CalendarStore) -> Call {
    Call {
        request: RequestId(1),
        account: ACCOUNT,
        work,
        notify: false,
        reached: false,
        calendars: store.calendars().into_iter().map(|calendar| (calendar.id, calendar.remote.clone())).collect(),
        rows: Vec::new(),
    }
}

#[test]
fn an_instance_deleted_stays_cancelled_until_its_series_goes_whole() {
    let service = service();
    let (mut syncing, mut store) = synced(&service);
    let instance = standup_on_the_14th(&store);
    let intent = CalendarIntent::Delete { occurrence: instance.clone(), scope: Scope::ThisEvent, notify: false };
    store.apply(intent, now(), || 7).unwrap();
    assert!(pass(&mut syncing, &mut store, &service, now() + HOLD).is_empty());
    let cancelled = service.event(TEAM, "standup_20261214T023000Z").expect("the instance's own row");
    assert_eq!(cancelled.status, Status::Cancelled);

    let series = EventId { instance: None, ..instance };
    let intent = CalendarIntent::Delete { occurrence: series, scope: Scope::AllEvents, notify: false };
    store.apply(intent, now(), || 7).unwrap();
    assert!(pass(&mut syncing, &mut store, &service, now() + HOLD * 2).is_empty());
    assert!(service.event(TEAM, "standup").is_none());
    assert!(service.event(TEAM, "standup_20261214T023000Z").is_none(), "gone with its series");
    assert!(pass(&mut syncing, &mut store, &service, now() + HOLD * 2 + FULL_PASS_EVERY).is_empty());
    assert!(shown(&store, TEAM).is_empty());
}

#[test]
fn a_token_run_out_has_the_calendar_read_whole_again() {
    let service = service();
    let (mut syncing, mut store) = synced(&service);
    service.expire_tokens();
    service.put(MINE, timed("lunch", "2026-12-09T05:00:00Z", "2026-12-09T06:00:00Z"));
    assert!(pass(&mut syncing, &mut store, &service, now() + FULL_PASS_EVERY).is_empty());
    assert_eq!(shown(&store, MINE), ["review", "lunch"]);
    assert!(matches!(store.listing(id_of(&store, MINE)), Some(Listing::Read { .. })));
}

#[test]
fn a_service_out_of_reach_pauses_the_calendars() {
    let service = service();
    let (mut syncing, mut store) = synced(&service);
    let unreachable = ServerError::Unavailable("The calendar service can’t be reached.".to_owned());
    service.fail_with(Some(unreachable.clone()));
    pass(&mut syncing, &mut store, &service, now() + FULL_PASS_EVERY);
    assert!(matches!(syncing.state(), State::Paused { error, .. } if *error == unreachable), "{:?}", syncing.state());
    assert_eq!(shown(&store, MINE), ["review"], "what was read stays");
}

#[test]
fn a_page_it_never_gave_is_garbled() {
    let service = service();
    let calendar = Calendar::new(CalendarId(1), ACCOUNT, MINE, MINE);
    let read = ore_calendar::sync::EventRead::Changes("v1".to_owned());
    let error = crate::calendar::CalendarSession::events(&mut service.session(), &calendar, &read, Some("p2"));
    assert!(matches!(error, Err(ServerError::Garbled(_))), "{error:?}");
}

#[test]
fn a_search_finds_what_holds_each_word_whenever_it_is_and_without_regard_to_case() {
    let service = service();
    let mut old = timed("Kickoff: Ledger", "2023-03-01T02:00:00Z", "2023-03-01T03:00:00Z");
    old.location = "Room 4B".to_owned();
    service.put(TEAM, old);
    let (mut syncing, mut store) = synced(&service);
    assert_eq!(shown(&store, TEAM).first().map(String::as_str), Some("standup"), "from before the year kept");

    let words = vec!["KICKOFF room".to_owned()];
    let job = syncing.search(&mut store, words.clone(), now());
    drive(&mut syncing, &mut store, &service, job, now());
    assert_eq!(syncing.searched(&words), Some(ore_calendar::sync::Searched::Done));
    assert_eq!(shown(&store, TEAM).first().map(String::as_str), Some("Kickoff: Ledger"));
    assert_eq!(shown(&store, MINE), ["review"], "the kickoff there has no room");
}

#[test]
fn when_someone_is_busy_comes_from_their_calendars_events_and_a_stranger_is_unknown() {
    let service = service();
    let mut free = timed("focus", "2026-12-07T05:00:00Z", "2026-12-07T06:00:00Z");
    free.availability = Availability::Free;
    service.put(MINE, free);
    service.put(MINE, timed("lunch", "2026-12-07T05:30:00Z", "2026-12-07T07:00:00Z"));
    let week = Window::new(at("2026-12-07T00:00:00Z"), at("2026-12-08T00:00:00Z"));
    let people = [MINE, "Team@Demo.Example", "stranger@example.org"].map(str::to_owned).to_vec();
    let busy = service.session().busy(&BusyQuery { people, window: week }).unwrap();
    let window = |start, end| Window::new(at(start), at(end));
    assert_eq!(busy[MINE], FreeBusy::Busy(vec![window("2026-12-07T05:30:00Z", "2026-12-07T07:00:00Z")]));
    assert_eq!(
        busy["Team@Demo.Example"],
        FreeBusy::Busy(vec![window("2026-12-07T02:30:00Z", "2026-12-07T02:45:00Z")]),
        "the weekly standup's instance that day, its calendar named without regard to case"
    );
    assert_eq!(busy["stranger@example.org"], FreeBusy::Unknown);

    service.fail_with(Some(ServerError::Unavailable("No connection.".to_owned())));
    let query = BusyQuery { people: vec![MINE.to_owned()], window: week };
    assert!(service.session().busy(&query).unwrap_err().stops_all());
}
