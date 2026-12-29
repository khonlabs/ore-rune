//! An account's calendars followed while the person sees them, many of them at once.

use jiff::SignedDuration;
use ore_calendar::sync::State;

use super::*;
use crate::Pace;

/// `seconds` after the account was synced.
fn after(seconds: i64) -> Timestamp {
    now() + SignedDuration::from_secs(seconds)
}

/// The account, with `count` calendars of courses beside its own two, all shown.
fn courses(count: usize) -> Arc<GoogleCalendar> {
    let google = google();
    for course in 0..count {
        let id = format!("course-{course}");
        google.add_calendar(json!({ "id": id, "summary": id, "accessRole": "reader", "selected": true }));
        google.put(&id, timed("lecture", "2026-12-09T02:00:00Z", "2026-12-09T04:00:00Z"));
    }
    google
}

#[test]
fn calendars_seen_show_what_changes_at_their_service_within_moments() {
    let google = google();
    let (mut syncing, mut store) = synced(&google);
    let mut session = session(&google);
    let job = syncing.follow(&mut store, Some(Pace::CLOSE), after(20));
    assert!(matches!(job, Some(Job::List { since: Some(_) })), "at once, as the person comes to them: {job:?}");
    drive(&mut syncing, &mut store, &mut session, job, after(20));
    assert_eq!(syncing.next_wake(&store), Some(after(35)), "and every so often from then on");

    google.put(TEAM, timed("retro", "2026-12-11T08:00:00Z", "2026-12-11T09:00:00Z"));
    google.put(PRIMARY, json!({ "id": "review", "status": "cancelled" }));
    assert_eq!(syncing.follow(&mut store, Some(Pace::CLOSE), after(34)), None, "not due yet");
    let job = syncing.wake(&mut store, after(35));
    assert_eq!(syncing.state().status(), Status::Updated(Some(now())), "nobody is shown a check");
    drive(&mut syncing, &mut store, &mut session, job, after(35));
    assert_eq!(titles(&store, SHARED), ["retro", "standup"]);
    assert_eq!(titles(&store, MINE), ["offsite"]);

    // A calendar ticked at Google Calendar comes with its events.
    google.add_calendar(json!({ "id": "lunch", "summary": "Lunch", "accessRole": "reader", "selected": true }));
    google.put("lunch", timed("khao soi", "2026-12-09T05:00:00Z", "2026-12-09T06:00:00Z"));
    let job = syncing.wake(&mut store, after(50));
    drive(&mut syncing, &mut store, &mut session, job, after(50));
    let lunch = store.calendar_named(ACCOUNT, "lunch").unwrap().id;
    assert_eq!(titles(&store, lunch), ["khao soi"]);
}

#[test]
fn calendars_nobody_sees_wait_for_the_full_pass() {
    let google = google();
    let (mut syncing, mut store) = synced(&google);
    let job = syncing.follow(&mut store, Some(Pace::EASY), after(1));
    drive(&mut syncing, &mut store, &mut session(&google), job, after(1));
    assert_eq!(syncing.next_wake(&store), Some(after(1) + Pace::EASY.wait()));
    assert!(syncing.follow(&mut store, Some(Pace::CLOSE), after(2)).is_some(), "closer, they are asked at once");
    let mut session = session(&google);
    let listed = run(&mut session, Job::List { since: None });
    let rest = syncing.finished(&mut store, listed, after(2)).job;
    drive(&mut syncing, &mut store, &mut session, rest, after(2));
    assert_eq!(syncing.follow(&mut store, None, after(3)), None);
    assert_eq!(syncing.next_wake(&store), Some(now() + FULL_PASS_EVERY));
}

#[test]
fn nothing_is_asked_while_paused_though_the_person_looks() {
    let google = google();
    let (mut syncing, mut store) = synced(&google);
    google.answer_next(Method::Get, refusing(503, "backendError", "Backend Error"));
    let job = syncing.follow(&mut store, Some(Pace::CLOSE), after(1));
    drive(&mut syncing, &mut store, &mut session(&google), job, after(1));
    let State::Paused { until, .. } = *syncing.state() else { panic!("{:?}", syncing.state()) };
    assert_eq!(syncing.next_wake(&store), Some(until));
    assert_eq!(syncing.wake(&mut store, after(20)), None);
}

#[test]
fn dozens_of_calendars_with_nothing_new_are_read_in_a_few_requests() {
    let google = courses(28);
    let (mut syncing, mut store) = synced(&google);
    assert_eq!(google.batches(), 2, "the weeks around today, twenty calendars at a time");
    google.put("course-17", timed("exam", "2026-12-16T02:00:00Z", "2026-12-16T05:00:00Z"));
    let (from, before) = (google.asked().len(), google.batches());
    let job = syncing.follow(&mut store, Some(Pace::CLOSE), after(20));
    drive(&mut syncing, &mut store, &mut session(&google), job, after(20));
    assert_eq!(google.batches() - before, 2);
    assert_eq!(google.asked().len() - from, 31, "the list, and each calendar once");
    let course = store.calendar_named(ACCOUNT, "course-17").unwrap().id;
    assert_eq!(titles(&store, course), ["exam", "lecture"]);
    assert_eq!(syncing.state().unread(), []);
}

#[test]
fn a_calendar_that_fails_among_many_fails_alone() {
    let google = courses(3);
    let (mut syncing, mut store) = synced(&google);
    google.put("course-2", timed("exam", "2026-12-16T02:00:00Z", "2026-12-16T05:00:00Z"));
    let list = syncing.handle(&mut store, SyncEvent::Refresh, after(1)).unwrap();
    let mut session = session(&google);
    let rest = syncing.finished(&mut store, run(&mut session, list), after(1)).job;
    assert!(matches!(&rest, Some(Job::ReadTogether(reads)) if reads.len() == 5), "{rest:?}");
    google.answer_next(Method::Get, refusing(404, "notFound", "Not Found"));
    drive(&mut syncing, &mut store, &mut session, rest, after(1));
    assert_eq!(syncing.state().unread().iter().map(|(id, _)| *id).collect::<Vec<_>>(), [MINE]);
    let course = store.calendar_named(ACCOUNT, "course-2").unwrap().id;
    assert_eq!(titles(&store, course), ["exam", "lecture"]);
}

#[test]
fn calendars_that_cant_be_read_together_are_read_one_by_one_until_a_pass_comes_through() {
    let google = courses(3);
    let (mut syncing, mut store) = synced(&google);
    let mut session = session(&google);
    let before = google.batches();
    google.answer_next_batch(refusing(503, "backendError", "Backend Error"));
    let job = syncing.handle(&mut store, SyncEvent::Refresh, after(1));
    drive(&mut syncing, &mut store, &mut session, job, after(1));
    let State::Paused { until, .. } = *syncing.state() else { panic!("{:?}", syncing.state()) };
    assert_eq!(google.batches() - before, 1);

    let job = syncing.wake(&mut store, until);
    drive(&mut syncing, &mut store, &mut session, job, until);
    assert_eq!(syncing.state().status(), Status::Updated(Some(until)));
    assert_eq!(google.batches() - before, 1, "each on its own");

    let job = syncing.handle(&mut store, SyncEvent::Refresh, until);
    drive(&mut syncing, &mut store, &mut session, job, until);
    assert_eq!(google.batches() - before, 2);
}

#[test]
fn a_change_handed_over_in_a_pass_has_what_was_read_ahead_read_again() {
    let google = courses(3);
    let (mut syncing, mut store) = synced(&google);
    let mut session = session(&google);
    let list = syncing.handle(&mut store, SyncEvent::Refresh, after(1)).unwrap();
    let reads = syncing.finished(&mut store, run(&mut session, list), after(1)).job.unwrap();
    let done = run(&mut session, reads);
    // Made and due while Google Calendar answers.
    let time = EventTime::timed(at("2026-12-10T07:00:00Z"), at("2026-12-10T08:00:00Z"), None);
    let event = new_event(store.calendar(MINE).unwrap(), time, &mut || 5);
    let id = event.id();
    store.apply(CalendarIntent::Create { event: Box::new(event), notify: false }, now() - HOLD, || 7).unwrap();
    let before = google.batches();
    let job = syncing.finished(&mut store, done, after(1)).job;
    assert!(matches!(&job, Some(Job::Perform(_))), "handed over first: {job:?}");
    drive(&mut syncing, &mut store, &mut session, job, after(1));
    assert_eq!(google.batches() - before, 1, "the four the pass had yet to come to");
    assert!(store.event(&id).is_some_and(|event| event.etag.is_some()));
}
