use std::sync::Arc;

use jiff::Timestamp;
use ore_calendar::busy::{BusyQuery, FreeBusy};
use ore_calendar::change::CalendarListChange;
use ore_calendar::intent::new_event;
use ore_calendar::request::{HOLD, Setback};
use ore_calendar::store::Listing;
use ore_calendar::sync::{Event as SyncEvent, EventRead, HORIZON, Searched, State};
use ore_calendar::{AccessRole, CalendarId, CalendarIntent, CalendarStore, EventTime, Window};
use ore_core::sync::{FULL_PASS_EVERY, Status};
use ore_core::{AccountId, ServerError};
use ore_net::Method;
use percent_encoding::percent_decode_str;
use serde_json::json;

use super::{Syncing, WHOLE_EVERY};
use crate::calendar::{CalendarSession, Done, Job, run};
use crate::google::testing::refusing;
use crate::google_calendar::testing::{GoogleCalendar, session};
use crate::kept::{Kept, Turn};

mod in_step;

const ACCOUNT: AccountId = AccountId(1);
const PRIMARY: &str = "me@gmail.com";
const TEAM: &str = "team@group.calendar.google.com";
const MINE: CalendarId = CalendarId(1);
const SHARED: CalendarId = CalendarId(2);

fn at(text: &str) -> Timestamp {
    text.parse().unwrap()
}

fn now() -> Timestamp {
    at("2026-12-06T03:00:00Z")
}

fn timed(id: &str, start: &str, end: &str) -> serde_json::Value {
    json!({ "id": id, "status": "confirmed", "summary": id, "start": { "dateTime": start }, "end": { "dateTime": end } })
}

/// Google Calendar with the account's own calendar and a shared one, both shown, and a calendar
/// of holidays not shown, never read. The own calendar has an event this week, one in March, and
/// one long gone.
fn google() -> Arc<GoogleCalendar> {
    let google = GoogleCalendar::new();
    google.add_calendar(json!({ "id": TEAM, "summary": "Team", "accessRole": "writer", "selected": true }));
    google.add_calendar(json!({ "id": "holidays", "summary": "Holidays", "accessRole": "reader" }));
    google.put(PRIMARY, timed("review", "2026-12-08T02:00:00Z", "2026-12-08T03:00:00Z"));
    google.put(PRIMARY, timed("offsite", "2027-03-01T02:00:00Z", "2027-03-01T09:00:00Z"));
    google.put(PRIMARY, timed("kickoff", "2024-11-01T02:00:00Z", "2024-11-01T03:00:00Z"));
    google.put(TEAM, timed("standup", "2026-12-07T02:30:00Z", "2026-12-07T02:45:00Z"));
    google
}

/// Does each job `job` leads to through `session`, at `now`, until there is none: the changes
/// that didn't go through.
fn drive(
    syncing: &mut Syncing,
    store: &mut CalendarStore,
    session: &mut dyn CalendarSession,
    job: Option<Job>,
    now: Timestamp,
) -> Vec<Setback> {
    let mut job = job;
    let mut setbacks = Vec::new();
    while let Some(next) = job {
        let Turn { job: after, news: more } = syncing.finished(store, run(session, next), now);
        setbacks.extend(more);
        job = after;
    }
    setbacks
}

/// What was asked of Google Calendar from `from` on, each as its path and the query it names
/// events or pages by.
fn asked(google: &GoogleCalendar, from: usize) -> Vec<String> {
    google.asked()[from..]
        .iter()
        .map(|request| {
            let url = request.url.trim_start_matches("https://www.googleapis.com/calendar/v3/");
            let (path, query) = url.split_once('?').unwrap_or((url, ""));
            let named: Vec<String> = query
                .split('&')
                .filter_map(|pair| pair.split_once('='))
                .filter(|(name, _)| ["timeMin", "timeMax", "syncToken", "pageToken", "q"].contains(name))
                .map(|(name, value)| format!("{name}={}", percent_decode_str(value).decode_utf8_lossy()))
                .collect();
            let path = percent_decode_str(path).decode_utf8_lossy().into_owned();
            let method = format!("{:?}", request.method).to_uppercase();
            format!("{method} {path} {}", named.join(" ")).trim_end().to_owned()
        })
        .collect()
}

fn titles(store: &CalendarStore, calendar: CalendarId) -> Vec<String> {
    let mut titles: Vec<String> = store
        .occurrences(Window::new(at("2020-01-01T00:00:00Z"), at("2030-01-01T00:00:00Z")), &jiff::tz::TimeZone::UTC)
        .into_iter()
        .filter(|occurrence| occurrence.event.calendar == calendar)
        .map(|occurrence| occurrence.event.title.clone())
        .collect();
    titles.sort();
    titles
}

/// The account synced once, at `now()`.
fn synced(google: &Arc<GoogleCalendar>) -> (Syncing, CalendarStore) {
    let mut syncing = Syncing::new(ACCOUNT, now());
    let mut store = CalendarStore::new();
    let job = syncing.wake(&mut store, now());
    drive(&mut syncing, &mut store, &mut session(google), job, now());
    (syncing, store)
}

#[test]
fn a_first_pass_shows_each_shown_calendar_soon_then_reads_each_whole_from_a_year_back() {
    let google = google();
    let (syncing, store) = synced(&google);
    let (glimpse_from, glimpse_to) = ("2026-10-25T03:00:00Z", "2027-02-14T03:00:00Z");
    let horizon = (now() - HORIZON).to_string();
    assert_eq!(
        asked(&google, 0),
        [
            "GET users/me/calendarList".to_owned(),
            "GET colors".to_owned(),
            "GET users/me/settings".to_owned(),
            format!("GET calendars/{PRIMARY}/events timeMin={glimpse_from} timeMax={glimpse_to}"),
            format!("GET calendars/{TEAM}/events timeMin={glimpse_from} timeMax={glimpse_to}"),
            format!("GET calendars/{PRIMARY}/events timeMin={horizon}"),
            format!("GET calendars/{TEAM}/events timeMin={horizon}"),
        ]
    );
    assert_eq!(titles(&store, MINE), ["offsite", "review"], "what ended over a year ago isn't read");
    assert_eq!(titles(&store, SHARED), ["standup"]);
    assert!(matches!(store.listing(MINE), Some(Listing::Read { .. })));
    let holidays = store.calendar_named(ACCOUNT, "holidays").unwrap().id;
    assert_eq!(store.listing(holidays), Some(&Listing::Unread), "not shown, never read");
    assert!(!store.account(ACCOUNT).unwrap().palette.events.is_empty());
    assert_eq!(syncing.state().status(), Status::Updated(Some(now())));
    assert_eq!(syncing.next_wake(&store), Some(now() + FULL_PASS_EVERY));
}

#[test]
fn a_later_pass_reads_only_what_changed_and_the_colours_and_settings_once_an_hour() {
    let google = google();
    let (mut syncing, mut store) = synced(&google);
    google.put(TEAM, timed("retro", "2026-12-11T08:00:00Z", "2026-12-11T09:00:00Z"));
    let from = google.asked().len();
    let later = now() + FULL_PASS_EVERY;
    let job = syncing.wake(&mut store, later);
    assert_eq!(job, Some(Job::List { since: Some("sync-7".to_owned()) }));
    drive(&mut syncing, &mut store, &mut session(&google), job, later);
    let reads = asked(&google, from);
    assert_eq!(reads.len(), 3, "{reads:?}");
    assert!(reads[1].contains(&format!("calendars/{PRIMARY}/events syncToken=")), "{reads:?}");
    assert!(reads[2].contains(&format!("calendars/{TEAM}/events syncToken=")), "{reads:?}");
    assert_eq!(titles(&store, SHARED), ["retro", "standup"]);

    let job = syncing.wake(&mut store, now() + WHOLE_EVERY);
    assert_eq!(job, Some(Job::List { since: None }), "the whole list, with the colours and settings");
}

#[test]
fn what_a_calendars_owner_changes_of_it_comes_with_the_whole_list() {
    let google = google();
    let (mut syncing, mut store) = synced(&google);
    // Google Calendar's token says nothing of these.
    google.change_calendar(TEAM, json!({ "summary": "Old team", "accessRole": "reader" }));
    let mut session = session(&google);
    let mut team_at = |now: Timestamp| {
        let job = syncing.wake(&mut store, now);
        drive(&mut syncing, &mut store, &mut session, job, now);
        let team = store.calendar(SHARED).unwrap();
        (team.summary.clone(), team.access)
    };
    assert_eq!(team_at(now() + FULL_PASS_EVERY), ("Team".to_owned(), AccessRole::Writer));
    assert_eq!(team_at(now() + WHOLE_EVERY), ("Old team".to_owned(), AccessRole::Reader));
}

#[test]
fn the_list_is_read_whole_when_the_person_asks_signs_in_again_or_sets_the_clock_back() {
    let google = google();
    for (event, at) in [
        (SyncEvent::Refresh, now()),
        (SyncEvent::SignedIn, now()),
        (SyncEvent::Refresh, now() + FULL_PASS_EVERY),
        (SyncEvent::Reconnect, now() - WHOLE_EVERY),
    ] {
        let (mut syncing, mut store) = synced(&google);
        let job = syncing.handle(&mut store, event.clone(), at);
        assert_eq!(job, Some(Job::List { since: None }), "{event:?} at {at}");
    }
}

#[test]
fn the_pages_of_a_read_are_asked_by_the_same_read_however_long_it_takes() {
    let google = google();
    google.page_by(1);
    google.put(PRIMARY, timed("lunch", "2026-12-09T05:00:00Z", "2026-12-09T06:00:00Z"));
    let mut syncing = Syncing::new(ACCOUNT, now());
    let mut store = CalendarStore::new();
    let mut job = syncing.wake(&mut store, now());
    let mut session = session(&google);
    let mut clock = now();
    while let Some(next) = job {
        clock += jiff::SignedDuration::from_secs(1);
        job = syncing.finished(&mut store, run(&mut session, next), clock).job;
    }
    let first: Vec<String> = asked(&google, 0)
        .into_iter()
        .filter(|read| read.starts_with(&format!("GET calendars/{PRIMARY}/events timeMin=2026-10")))
        .collect();
    assert_eq!(first.len(), 2, "a page for each of the two events in the weeks around today: {first:?}");
    let query = |read: &str| read.split(" pageToken").next().unwrap().to_owned();
    assert!(first.iter().all(|read| query(read) == query(&first[0])), "{first:?}");
    assert_eq!(titles(&store, MINE), ["lunch", "offsite", "review"]);
}

#[test]
fn a_token_run_out_has_the_calendar_read_whole_again_and_what_went_meanwhile_taken_out() {
    let google = google();
    let (mut syncing, mut store) = synced(&google);
    google.forget_tokens();
    google.put(PRIMARY, json!({ "id": "review", "status": "cancelled" }));
    let later = now() + FULL_PASS_EVERY;
    let job = syncing.wake(&mut store, later);
    let from = google.asked().len();
    drive(&mut syncing, &mut store, &mut session(&google), job, later);
    let horizon = (later - HORIZON).to_string();
    assert!(asked(&google, from).contains(&format!("GET calendars/{PRIMARY}/events timeMin={horizon}")));
    assert_eq!(titles(&store, MINE), ["offsite"]);
    assert!(matches!(store.listing(MINE), Some(Listing::Read { .. })));
}

#[test]
fn changes_made_here_reach_google_calendar_and_its_copies_take_their_place() {
    let google = google();
    let (mut syncing, mut store) = synced(&google);
    let calendar = store.calendar(MINE).unwrap().clone();
    let time = EventTime::timed(at("2026-12-10T07:00:00Z"), at("2026-12-10T08:00:00Z"), None);
    let mut random = 0_u128;
    let mut event = new_event(&calendar, time, &mut || {
        random += 1;
        random
    });
    event.title = "Planning".to_owned();
    let id = event.id();
    let intent = CalendarIntent::Create { event: Box::new(event), notify: false };
    store.apply(intent, now(), || 7).unwrap();
    assert_eq!(syncing.next_wake(&store), Some(now() + HOLD));

    let job = syncing.wake(&mut store, now() + HOLD);
    assert!(matches!(job, Some(Job::Perform(ref calls)) if calls.len() == 1));
    assert!(drive(&mut syncing, &mut store, &mut session(&google), job, now() + HOLD).is_empty());
    assert!(store.event(&id).unwrap().etag.is_some(), "Google Calendar's copy");
    assert!(google.event(PRIMARY, &id.event).is_some());
    assert_eq!(syncing.next_wake(&store), Some(now() + FULL_PASS_EVERY), "a pass of its own, resting as before");
}

#[test]
fn a_change_google_calendar_refuses_is_kept_for_the_person_and_said_why() {
    let google = google();
    let (mut syncing, mut store) = synced(&google);
    let calendar = store.calendar(MINE).unwrap().clone();
    let time = EventTime::timed(at("2026-12-10T07:00:00Z"), at("2026-12-10T08:00:00Z"), None);
    let event = new_event(&calendar, time, &mut || 9);
    store.apply(CalendarIntent::Create { event: Box::new(event), notify: false }, now(), || 7).unwrap();
    let why = "You need to have writer access to this calendar.";
    google.answer_next(Method::Post, refusing(403, "requiredAccessLevel", why));
    let job = syncing.wake(&mut store, now() + HOLD);
    let setbacks = drive(&mut syncing, &mut store, &mut session(&google), job, now() + HOLD);
    assert!(matches!(&setbacks[..], [Setback::NotSaved { reason, .. }] if reason == why), "{setbacks:?}");
}

#[test]
fn a_calendar_that_cant_be_read_lets_the_others_be_and_says_why() {
    let google = google();
    let (mut syncing, mut store) = synced(&google);
    let later = now() + FULL_PASS_EVERY;
    let list = syncing.wake(&mut store, later).unwrap();
    let mut session = session(&google);
    let read_mine = syncing.finished(&mut store, run(&mut session, list), later).job.unwrap();
    google.answer_next(Method::Get, refusing(404, "notFound", "Not Found"));
    let rest = syncing.finished(&mut store, run(&mut session, read_mine), later).job;
    assert!(matches!(&rest, Some(Job::Read { calendar, .. }) if calendar.id == SHARED));
    drive(&mut syncing, &mut store, &mut session, rest, later);
    let gone = ServerError::Refused("Google Calendar no longer has the calendar “me@gmail.com”.".to_owned());
    assert_eq!(syncing.state().unread(), [(MINE, gone.clone())]);
    assert_eq!(syncing.state().status(), Status::Failed(gone));
    assert_eq!(titles(&store, MINE), ["offsite", "review"], "what it had stays");
}

#[test]
fn a_failure_that_stops_everything_pauses_with_the_changes_asked_again_later() {
    let google = google();
    let (mut syncing, mut store) = synced(&google);
    let calendar = store.calendar(MINE).unwrap().clone();
    let time = EventTime::timed(at("2026-12-10T07:00:00Z"), at("2026-12-10T08:00:00Z"), None);
    let event = new_event(&calendar, time, &mut || 11);
    store.apply(CalendarIntent::Create { event: Box::new(event), notify: false }, now(), || 7).unwrap();
    google.answer_next(Method::Post, refusing(503, "backendError", "Backend Error"));
    let asked_at = now() + HOLD;
    let job = syncing.wake(&mut store, asked_at);
    assert!(drive(&mut syncing, &mut store, &mut session(&google), job, asked_at).is_empty());
    assert!(matches!(syncing.state(), State::Paused { error: ServerError::Unavailable(_), .. }));
    assert!(store.requests_due(ACCOUNT).is_some_and(|due| due > asked_at), "asked again, later");
    assert_eq!(google.ids(PRIMARY).len(), 3, "not made");
}

#[test]
fn going_back_past_the_horizon_reads_the_months_there_once_for_each_calendar_shown() {
    let google = google();
    let (mut syncing, mut store) = synced(&google);
    let listing = store.listing(MINE).cloned();
    let from = google.asked().len();
    let week = Window::new(at("2024-10-28T00:00:00Z"), at("2024-11-04T00:00:00Z"));
    let job = syncing.see(&mut store, week, now());
    assert_eq!(syncing.see(&mut store, week, now()), None, "being read already");
    drive(&mut syncing, &mut store, &mut session(&google), job, now());
    let (start, end) = ("2024-10-01T00:00:00Z", "2024-12-01T00:00:00Z");
    assert_eq!(
        asked(&google, from),
        [
            format!("GET calendars/{PRIMARY}/events timeMin={start} timeMax={end}"),
            format!("GET calendars/{TEAM}/events timeMin={start} timeMax={end}"),
        ],
        "the holidays, not shown, aren't read"
    );
    assert_eq!(titles(&store, MINE), ["kickoff", "offsite", "review"]);
    assert_eq!(store.listing(MINE).cloned(), listing, "kept in step as before");
    assert_eq!(syncing.state().status(), Status::Updated(Some(now())));

    let day = Window::new(at("2024-11-01T00:00:00Z"), at("2024-11-02T00:00:00Z"));
    assert_eq!(syncing.see(&mut store, day, now()), None, "read once");
    let from = google.asked().len();
    let years = Window::new(at("2024-01-01T00:00:00Z"), at("2027-01-01T00:00:00Z"));
    let job = syncing.see(&mut store, years, now());
    drive(&mut syncing, &mut store, &mut session(&google), job, now());
    let horizon = (now() - HORIZON).to_string();
    let (january, october, december) = ("2024-01-01T00:00:00Z", "2024-10-01T00:00:00Z", "2024-12-01T00:00:00Z");
    assert_eq!(
        asked(&google, from),
        [
            format!("GET calendars/{PRIMARY}/events timeMin={january} timeMax={october}"),
            format!("GET calendars/{PRIMARY}/events timeMin={december} timeMax={horizon}"),
            format!("GET calendars/{TEAM}/events timeMin={january} timeMax={october}"),
            format!("GET calendars/{TEAM}/events timeMin={december} timeMax={horizon}"),
        ],
        "the months not read yet, up to the horizon"
    );
}

#[test]
fn a_stretch_that_cant_be_read_is_asked_again_when_the_person_goes_back() {
    let google = google();
    let (mut syncing, mut store) = synced(&google);
    let week = Window::new(at("2024-10-28T00:00:00Z"), at("2024-11-04T00:00:00Z"));
    google.answer_next(Method::Get, refusing(404, "notFound", "Not Found"));
    let job = syncing.see(&mut store, week, now());
    drive(&mut syncing, &mut store, &mut session(&google), job, now());
    assert_eq!(syncing.state().unread(), [], "the calendar is no less in step");
    assert_eq!(syncing.state().status(), Status::Updated(Some(now())));
    assert_eq!(titles(&store, MINE), ["offsite", "review"]);

    let job = syncing.see(&mut store, week, now());
    assert!(
        matches!(&job, Some(Job::Read { calendar, read: EventRead::Past(_), .. }) if calendar.id == MINE),
        "{job:?}"
    );
    drive(&mut syncing, &mut store, &mut session(&google), job, now());
    assert_eq!(titles(&store, MINE), ["kickoff", "offsite", "review"]);
    assert_eq!(syncing.see(&mut store, week, now()), None);
}

#[test]
fn a_calendar_shown_for_the_first_time_is_read_and_for_the_page_seen_too() {
    let google = google();
    let (mut syncing, mut store) = synced(&google);
    let week = Window::new(at("2024-10-28T00:00:00Z"), at("2024-11-04T00:00:00Z"));
    let job = syncing.see(&mut store, week, now());
    drive(&mut syncing, &mut store, &mut session(&google), job, now());

    let holidays = store.calendar_named(ACCOUNT, "holidays").unwrap().id;
    let change = CalendarListChange::Selected(true);
    store.apply(CalendarIntent::ChangeCalendar { calendar: holidays, change }, now(), || 7).unwrap();
    let from = google.asked().len();
    let job = syncing.see(&mut store, week, now());
    drive(&mut syncing, &mut store, &mut session(&google), job, now());
    let horizon = (now() - HORIZON).to_string();
    assert_eq!(
        asked(&google, from),
        [
            "GET calendars/holidays/events timeMin=2026-10-25T03:00:00Z timeMax=2027-02-14T03:00:00Z".to_owned(),
            "GET calendars/holidays/events timeMin=2024-10-01T00:00:00Z timeMax=2024-12-01T00:00:00Z".to_owned(),
            format!("GET calendars/holidays/events timeMin={horizon}"),
        ]
    );
    assert_eq!(syncing.see(&mut store, week, now()), None, "all of it is here");
}

#[test]
fn a_calendar_the_last_full_pass_couldnt_read_waits_for_the_next_though_the_person_sees_it() {
    let google = google();
    let (mut syncing, mut store) = (Syncing::new(ACCOUNT, now()), CalendarStore::new());
    let list = syncing.wake(&mut store, now()).unwrap();
    let read_mine = syncing.finished(&mut store, run(&mut session(&google), list), now()).job;
    google.answer_next(Method::Get, refusing(404, "notFound", "Not Found"));
    drive(&mut syncing, &mut store, &mut session(&google), read_mine, now());
    assert_eq!(store.listing(MINE), Some(&Listing::Unread));
    let week = Window::new(at("2026-12-07T00:00:00Z"), at("2026-12-14T00:00:00Z"));
    assert_eq!(syncing.see(&mut store, week, now()), None);
}

/// The words "kickoff" asks a calendar service's search for.
fn kickoff() -> Vec<String> {
    vec!["kickoff".to_owned()]
}

#[test]
fn a_search_asks_google_calendar_of_each_calendar_shown_and_keeps_what_it_finds() {
    let google = google();
    google.put(TEAM, timed("Kickoff party", "2023-06-01T10:00:00Z", "2023-06-01T12:00:00Z"));
    let (mut syncing, mut store) = synced(&google);
    let listing = store.listing(MINE).cloned();
    assert_eq!(syncing.searched(&kickoff()), None, "not asked yet");
    let from = google.asked().len();
    let job = syncing.search(&mut store, kickoff(), now());
    assert_eq!(syncing.searched(&kickoff()), Some(Searched::Searching));
    assert_eq!(syncing.state().status(), Status::Updated(Some(now())), "the person isn't shown a check");
    drive(&mut syncing, &mut store, &mut session(&google), job, now());
    assert_eq!(
        asked(&google, from),
        [format!("GET calendars/{PRIMARY}/events q=kickoff"), format!("GET calendars/{TEAM}/events q=kickoff")],
        "the holidays, not shown, aren't searched"
    );
    assert_eq!(syncing.searched(&kickoff()), Some(Searched::Done));
    assert_eq!(syncing.searched(&["party".to_owned()]), None, "for other words");
    assert_eq!(titles(&store, MINE), ["kickoff", "offsite", "review"]);
    assert_eq!(titles(&store, SHARED), ["Kickoff party", "standup"]);
    assert_eq!(store.listing(MINE).cloned(), listing, "kept in step as before");
}

#[test]
fn a_search_asks_once_for_each_run_of_words() {
    let google = google();
    let (mut syncing, mut store) = synced(&google);
    let from = google.asked().len();
    let words = vec!["team kickoff".to_owned(), "team offsite".to_owned()];
    let job = syncing.search(&mut store, words.clone(), now());
    drive(&mut syncing, &mut store, &mut session(&google), job, now());
    let asked: Vec<String> = asked(&google, from).into_iter().filter(|asked| asked.contains(PRIMARY)).collect();
    assert_eq!(
        asked,
        [
            format!("GET calendars/{PRIMARY}/events q=team kickoff"),
            format!("GET calendars/{PRIMARY}/events q=team offsite")
        ]
    );
    assert_eq!(syncing.searched(&words), Some(Searched::Done));
}

#[test]
fn a_calendar_that_cant_be_searched_fails_the_search_and_its_calendar_stays_in_step() {
    let google = google();
    let (mut syncing, mut store) = synced(&google);
    google.answer_next(Method::Get, refusing(404, "notFound", "Not Found"));
    let job = syncing.search(&mut store, kickoff(), now());
    drive(&mut syncing, &mut store, &mut session(&google), job, now());
    assert!(matches!(syncing.searched(&kickoff()), Some(Searched::Failed(ServerError::Refused(_)))));
    assert_eq!(syncing.state().unread(), [], "the calendar is no less in step");
    assert_eq!(syncing.state().status(), Status::Updated(Some(now())));

    let job = syncing.search(&mut store, kickoff(), now());
    assert_eq!(syncing.searched(&kickoff()), Some(Searched::Searching), "asked again");
    drive(&mut syncing, &mut store, &mut session(&google), job, now());
    assert_eq!(syncing.searched(&kickoff()), Some(Searched::Done));
    assert_eq!(titles(&store, MINE), ["kickoff", "offsite", "review"]);
}

#[test]
fn a_search_while_the_account_cant_reach_google_calendar_fails_at_once_with_why() {
    let google = google();
    let (mut syncing, mut store) = synced(&google);
    google.answer_next(Method::Get, refusing(503, "backendError", "Backend Error"));
    let job = syncing.search(&mut store, kickoff(), now());
    drive(&mut syncing, &mut store, &mut session(&google), job, now());
    let paused = syncing.searched(&kickoff());
    assert!(matches!(paused, Some(Searched::Failed(ServerError::Unavailable(_)))), "{paused:?}");
    assert!(matches!(syncing.state(), State::Paused { .. }));

    assert_eq!(syncing.search(&mut store, kickoff(), now()), None, "nothing is asked while paused");
    assert!(matches!(syncing.searched(&kickoff()), Some(Searched::Failed(ServerError::Unavailable(_)))));
}

const LUNCH: &str = "lunch@example.com";

#[test]
fn a_calendar_added_between_passes_is_put_on_the_list_then_read_first_and_the_app_hears_once() {
    let google = google();
    google.share(json!({ "id": LUNCH, "summary": "Lunch Club", "accessRole": "reader" }));
    let (mut syncing, mut store) = synced(&google);
    let from = google.asked().len();
    let job = syncing.add(&mut store, LUNCH.to_owned(), now());
    assert!(matches!(&job, Some(Job::Subscribe { remote }) if remote == LUNCH));
    assert!(syncing.take_added().is_empty(), "still being added");
    drive(&mut syncing, &mut store, &mut session(&google), job, now());

    let lunch = store.calendar_named(ACCOUNT, LUNCH).unwrap().id;
    assert!(store.calendar(lunch).is_some_and(|calendar| calendar.selected));
    assert!(matches!(store.listing(lunch), Some(Listing::Read { .. })), "read first, then whole");
    let (glimpse_from, glimpse_to) = ("2026-10-25T03:00:00Z", "2027-02-14T03:00:00Z");
    assert_eq!(
        asked(&google, from),
        [
            "POST users/me/calendarList".to_owned(),
            format!("GET calendars/{LUNCH}/events timeMin={glimpse_from} timeMax={glimpse_to}"),
            format!("GET calendars/{LUNCH}/events timeMin={}", now() - HORIZON),
        ]
    );
    assert_eq!(syncing.take_added(), [(LUNCH.to_owned(), Ok(lunch))]);
    assert!(syncing.take_added().is_empty(), "taken once");
    assert_eq!(syncing.state().status(), Status::Updated(Some(now())), "resting as before");
}

#[test]
fn a_calendar_google_wont_add_leaves_the_others_in_step_and_says_why() {
    let google = google();
    let (mut syncing, mut store) = synced(&google);
    let job = syncing.add(&mut store, "nobody@example.com".to_owned(), now());
    drive(&mut syncing, &mut store, &mut session(&google), job, now());
    let refused = ServerError::Refused(crate::calendar::NOT_FOUND.to_owned());
    assert_eq!(syncing.take_added(), [("nobody@example.com".to_owned(), Err(refused))]);
    assert_eq!(syncing.state().status(), Status::Updated(Some(now())));
}

#[test]
fn a_calendar_added_while_paused_is_tried_again_and_while_signed_out_fails_at_once() {
    let google = google();
    let (mut syncing, mut store) = synced(&google);
    google.answer_next(Method::Get, refusing(503, "backendError", "Backend Error"));
    let job = syncing.handle(&mut store, SyncEvent::Refresh, now());
    drive(&mut syncing, &mut store, &mut session(&google), job, now());
    assert!(matches!(syncing.state(), State::Paused { .. }));

    let job = syncing.add(&mut store, LUNCH.to_owned(), now());
    assert!(matches!(&job, Some(Job::Subscribe { .. })), "paused, it tries again for it");
    let signed_out = ServerError::NoCredentials;
    let refused = Done::Subscribed { remote: LUNCH.to_owned(), result: Err(signed_out.clone()) };
    syncing.finished(&mut store, refused, now());
    assert_eq!(syncing.state(), &State::SignedOut);
    assert_eq!(syncing.take_added(), [(LUNCH.to_owned(), Err(signed_out.clone()))]);

    assert_eq!(syncing.add(&mut store, LUNCH.to_owned(), now()), None, "nothing is asked signed out");
    assert_eq!(syncing.take_added(), [(LUNCH.to_owned(), Err(signed_out))]);
}

#[test]
fn a_worker_that_stops_ends_what_is_still_being_added_and_leaves_what_ended() {
    let google = google();
    let (mut syncing, mut store) = synced(&google);
    let job = syncing.add(&mut store, LUNCH.to_owned(), now());
    assert!(matches!(&job, Some(Job::Subscribe { .. })));
    let stopped = ServerError::Unavailable("The worker stopped.".to_owned());
    syncing.lost_worker(&mut store, stopped.clone(), now());
    syncing.lost_worker(&mut store, ServerError::NoCredentials, now());
    assert_eq!(syncing.take_added(), [(LUNCH.to_owned(), Err(stopped))], "ended once, by the first");
    assert_eq!(syncing.take_added(), []);
}

/// Asking when the account itself and a stranger are busy on the day `now` falls on.
fn busy_query() -> BusyQuery {
    let people = vec![PRIMARY.to_owned(), "stranger@example.org".to_owned()];
    BusyQuery { people, window: Window::new(at("2026-12-06T17:00:00Z"), at("2026-12-07T17:00:00Z")) }
}

#[test]
fn when_people_are_busy_is_asked_between_passes_and_the_app_hears_once() {
    let google = google();
    google.put(PRIMARY, timed("review", "2026-12-07T02:00:00Z", "2026-12-07T03:00:00Z"));
    let (mut syncing, mut store) = synced(&google);
    let query = busy_query();
    let job = syncing.find_busy(&mut store, query.clone(), now());
    assert!(matches!(&job, Some(Job::Busy { query: asked }) if *asked == query));
    assert_eq!(syncing.take_busy(), None, "still asked");
    drive(&mut syncing, &mut store, &mut session(&google), job, now());

    let (asked, found) = syncing.take_busy().unwrap();
    assert_eq!(asked, query);
    let found = found.unwrap();
    let review = Window::new(at("2026-12-07T02:00:00Z"), at("2026-12-07T03:00:00Z"));
    assert_eq!(found[PRIMARY], FreeBusy::Busy(vec![review]));
    assert_eq!(found["stranger@example.org"], FreeBusy::Unknown);
    assert_eq!(syncing.take_busy(), None, "taken once");
    assert_eq!(syncing.state().status(), Status::Updated(Some(now())), "resting as before");
}

#[test]
fn an_answer_to_what_the_person_moved_on_from_is_let_go() {
    let google = google();
    let (mut syncing, mut store) = synced(&google);
    let earlier = busy_query();
    let job = syncing.find_busy(&mut store, earlier.clone(), now());
    let later = BusyQuery { people: vec![PRIMARY.to_owned()], ..earlier };
    assert_eq!(syncing.find_busy(&mut store, later.clone(), now()), None, "asked after the question under way");
    let turn = syncing.finished(&mut store, run(&mut session(&google), job.unwrap()), now());
    assert_eq!(syncing.take_busy(), None, "the first answer is for a question no longer asked");
    drive(&mut syncing, &mut store, &mut session(&google), turn.job, now());
    assert_eq!(syncing.take_busy().map(|(asked, _)| asked), Some(later));
}

#[test]
fn nobody_is_asked_about_signed_out_and_a_worker_that_stops_ends_what_is_asked() {
    let google = google();
    let (mut syncing, mut store) = synced(&google);
    let job = syncing.find_busy(&mut store, busy_query(), now());
    assert!(job.is_some());
    let stopped = ServerError::Unavailable("The worker stopped.".to_owned());
    syncing.lost_worker(&mut store, stopped.clone(), now());
    assert_eq!(syncing.take_busy(), Some((busy_query(), Err(stopped))));

    syncing.handle(&mut store, SyncEvent::Refresh, now());
    syncing.finished(&mut store, Done::Listed { whole: true, result: Err(ServerError::NoCredentials) }, now());
    assert_eq!(syncing.state(), &State::SignedOut);
    assert_eq!(syncing.find_busy(&mut store, busy_query(), now()), None);
    assert_eq!(syncing.take_busy(), Some((busy_query(), Err(ServerError::NoCredentials))));
}

#[test]
fn an_event_deleted_after_the_first_look_and_before_the_whole_read_goes() {
    let google = google();
    let mut syncing = Syncing::new(ACCOUNT, now());
    let mut store = CalendarStore::new();
    let mut session = session(&google);
    let mut job = syncing.wake(&mut store, now());
    while let Some(next) = job {
        if matches!(&next, Job::Read { calendar, read: EventRead::Since(_), page: None } if calendar.id == MINE) {
            assert_eq!(titles(&store, MINE), ["review"], "the weeks around today, looked at first");
            google.put(PRIMARY, json!({ "id": "review", "status": "cancelled" }));
        }
        job = syncing.finished(&mut store, run(&mut session, next), now()).job;
    }
    assert_eq!(titles(&store, MINE), ["offsite"], "the whole read didn't list it: it went meanwhile");
    assert!(matches!(store.listing(MINE), Some(Listing::Read { .. })));
}
