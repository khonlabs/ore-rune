use jiff::Timestamp;
use ore_core::ServerError;
use ore_core::sync::{FULL_PASS_EVERY, Last, Status, step};

use crate::CalendarId;
use crate::sync::asked::Adding;
use crate::sync::tests::{DONE, HOME, WORK, at, offline, paused, read, reading_work, refused, synced};
use crate::sync::{Answer, Ask, CalendarTask, Effect, Event, EventRead, Page, Progress, State};

const TEAM: CalendarId = CalendarId(3);

/// Adding the calendar known by `remote`.
fn subscribe(remote: &str) -> Effect {
    Effect::Do(CalendarTask::Subscribe { remote: remote.to_owned() })
}

/// Asks for the calendar known by `remote` on the list in `state` at `now`: the adding that follows
/// it, and what the step asked.
fn add(state: &mut State, remote: &str, now: Timestamp) -> (Adding, Effect) {
    let mut adding = Adding::new(remote.to_owned());
    let effect = step(state, Event::Asked(Ask::Subscribe(remote.to_owned())), now);
    adding.settle(state);
    (adding, effect)
}

#[test]
fn a_calendar_added_between_passes_is_read_first_then_the_account_rests_as_before() {
    let mut state = synced(at(0));
    let (mut adding, effect) = add(&mut state, "team@example.com", at(10));
    assert_eq!(effect, subscribe("team@example.com"));
    assert_eq!(state.status(), Status::Updated(Some(at(0))), "the person isn't shown a check");
    assert_eq!(adding.ended(), None);

    adding.answered(Ok(TEAM));
    assert_eq!(step(&mut state, Event::Did(Answer::Subscribed(Some(TEAM))), at(11)), read(TEAM, None));
    assert_eq!(adding.ended(), Some(&Ok(TEAM)));
    assert_eq!(
        step(&mut state, Event::Did(Answer::Read(Progress::Later)), at(12)),
        read(TEAM, None),
        "then the rest of it"
    );
    assert_eq!(step(&mut state, DONE, at(13)), Effect::Changed);
    assert_eq!(state, synced(at(0)));
}

#[test]
fn a_calendar_added_that_doesnt_show_is_left_unread() {
    let mut state = synced(at(0));
    add(&mut state, "team@example.com", at(10));
    assert_eq!(step(&mut state, Event::Did(Answer::Subscribed(None)), at(11)), Effect::Changed);
    assert_eq!(state, synced(at(0)));
}

#[test]
fn calendars_added_during_a_pass_come_after_its_job_in_the_order_asked() {
    let mut state = reading_work();
    assert_eq!(add(&mut state, "team@example.com", at(2)).1, Effect::None);
    assert_eq!(add(&mut state, "lunch@example.com", at(3)).1, Effect::None);
    assert_eq!(step(&mut state, DONE, at(4)), subscribe("team@example.com"));
    assert_eq!(step(&mut state, Event::Did(Answer::Subscribed(Some(TEAM))), at(5)), read(TEAM, None));
    assert_eq!(step(&mut state, DONE, at(6)), subscribe("lunch@example.com"));
    assert_eq!(step(&mut state, Event::Failed(refused()), at(7)), read(HOME, None));
    assert_eq!(step(&mut state, DONE, at(8)), Effect::Changed);
    assert_eq!(state, synced(at(8)), "a calendar not added leaves the others in step");
}

#[test]
fn a_calendar_added_while_paused_is_tried_first_in_the_full_pass_it_brings() {
    let mut state = paused(100, offline(), 2);
    let (_, effect) = add(&mut state, "team@example.com", at(10));
    assert_eq!(effect, subscribe("team@example.com"));
    assert_eq!(state.status(), Status::Checking);
    assert_eq!(step(&mut state, Event::Refresh, at(11)), Effect::None, "the pass makes the one asked for");
    assert_eq!(step(&mut state, Event::Failed(offline()), at(12)), Effect::Changed);
    assert!(matches!(state, State::Paused { failures: 3, .. }), "the same failure again pauses longer");

    let (_, effect) = add(&mut state, "team@example.com", at(20));
    assert_eq!(effect, subscribe("team@example.com"));
    assert_eq!(step(&mut state, Event::Did(Answer::Subscribed(Some(TEAM))), at(21)), read(TEAM, None));
    assert_eq!(step(&mut state, DONE, at(22)), Effect::List { hurry: true });
    assert_eq!(step(&mut state, Event::Listed(vec![WORK]), at(23)), read(WORK, None));
    assert_eq!(step(&mut state, DONE, at(24)), Effect::Changed);
    assert_eq!(state, synced(at(24)));
}

#[test]
fn nothing_is_added_while_signed_out() {
    let mut state = State::SignedOut;
    let (adding, effect) = add(&mut state, "team@example.com", at(10));
    assert_eq!(effect, Effect::None);
    assert_eq!(state, State::SignedOut);
    assert_eq!(adding.ended(), Some(&Err(ServerError::NoCredentials)));
}

#[test]
fn adding_fails_when_the_account_stops_before_its_service_is_asked() {
    let mut state = reading_work();
    let (mut adding, _) = add(&mut state, "team@example.com", at(2));
    assert_eq!(step(&mut state, Event::Failed(offline()), at(3)), Effect::Changed);
    adding.settle(&state);
    assert_eq!(adding.ended(), Some(&Err(offline())));
    adding.answered(Ok(TEAM));
    assert_eq!(adding.ended(), Some(&Err(offline())), "it ended once");
}

#[test]
fn what_the_person_asked_for_goes_on_after_a_pass_that_ends_short() {
    let mut state = State::new(at(0));
    step(&mut state, Event::Tick, at(0));
    let (mut adding, _) = add(&mut state, "team@example.com", at(1));
    step(&mut state, Event::Asked(Ask::Search(vec![(HOME, "lunch".to_owned())])), at(1));
    let page = Page { read: EventRead::Matching("lunch".to_owned()), token: None };
    let search = Effect::Do(CalendarTask::Read { calendar: HOME, page: Some(page) });
    let garbled = ServerError::Garbled("Google Calendar sent a calendar Ore couldn’t read.".to_owned());
    assert_eq!(step(&mut state, Event::Failed(garbled.clone()), at(2)), subscribe("team@example.com"));
    adding.settle(&state);
    assert_eq!(adding.ended(), None, "still to be asked");
    assert_eq!(state.status(), Status::Failed(garbled.clone()), "as the pass left it");
    assert_eq!(step(&mut state, Event::Failed(refused()), at(3)), search);
    assert_eq!(step(&mut state, DONE, at(4)), Effect::Changed);
    assert_eq!(state, State::Resting { next: at(2) + FULL_PASS_EVERY, last: Last::Failed { at: at(2), why: garbled } });
}
