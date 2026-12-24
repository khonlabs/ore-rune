use jiff::Timestamp;
use ore_core::ServerError;
use ore_core::sync::{Status, step};

use super::{Search, Searched};
use crate::CalendarId;
use crate::sync::tests::{DONE, HOME, WORK, at, offline, paused, read, reading_work, refused, synced};
use crate::sync::{Ask, CalendarTask, Effect, Event, EventRead, Page, State, searching};

/// Searching `calendar`'s service for `words`, from the first page.
fn read_matching(calendar: CalendarId, words: &str) -> Effect {
    let page = Page { read: EventRead::Matching(words.to_owned()), token: None };
    Effect::Do(CalendarTask::Read { calendar, page: Some(page) })
}

/// Asks for `words` on each of `calendars` in `state` at `now`: the search that follows it, and
/// what the step asked.
fn ask(state: &mut State, calendars: &[CalendarId], words: &str, now: Timestamp) -> (Search, Effect) {
    let mut search = Search::new(vec![words.to_owned()]);
    let searches = calendars.iter().map(|calendar| (*calendar, words.to_owned())).collect();
    let effect = step(state, Event::Asked(Ask::Search(searches)), now);
    search.settle(state);
    (search, effect)
}

#[test]
fn a_search_between_passes_reads_each_calendar_quietly_and_rests_as_before() {
    let mut state = synced(at(0));
    let (mut search, effect) = ask(&mut state, &[WORK, HOME], "lunch", at(10));
    assert_eq!(effect, read_matching(WORK, "lunch"));
    assert_eq!(state.status(), Status::Updated(Some(at(0))), "the person isn't shown a check");
    assert_eq!(searching(&state).collect::<Vec<_>>(), vec![(WORK, "lunch"), (HOME, "lunch")]);
    assert_eq!(search.searched(), Searched::Searching);

    assert_eq!(step(&mut state, DONE, at(11)), read_matching(HOME, "lunch"));
    search.settle(&state);
    assert_eq!(search.searched(), Searched::Searching);
    assert_eq!(step(&mut state, DONE, at(12)), Effect::Changed);
    search.settle(&state);
    assert_eq!(search.searched(), Searched::Done);
    assert_eq!(state, synced(at(0)));
    assert!(search.is_for(&["lunch".to_owned()]));
}

#[test]
fn a_search_during_a_pass_reads_after_its_jobs_in_place_of_one_yet_to_start() {
    let mut state = reading_work();
    let (_, effect) = ask(&mut state, &[HOME], "lunch", at(2));
    assert_eq!(effect, Effect::None);
    let (mut search, effect) = ask(&mut state, &[HOME], "dinner", at(3));
    assert_eq!(effect, Effect::None);
    assert_eq!(searching(&state).collect::<Vec<_>>(), vec![(HOME, "dinner")]);
    assert_eq!(step(&mut state, DONE, at(4)), read(HOME, None));
    assert_eq!(step(&mut state, DONE, at(5)), read_matching(HOME, "dinner"));
    assert_eq!(step(&mut state, DONE, at(6)), Effect::Changed);
    search.settle(&state);
    assert_eq!(search.searched(), Searched::Done);
    assert_eq!(state, synced(at(6)));
}

#[test]
fn a_calendar_that_cant_be_searched_fails_the_search_and_leaves_the_calendar_in_step() {
    let mut state = synced(at(0));
    let (mut search, _) = ask(&mut state, &[WORK, HOME], "lunch", at(10));
    search.failed(&EventRead::Matching("lunch".to_owned()), &refused());
    assert_eq!(step(&mut state, Event::Failed(refused()), at(11)), read_matching(HOME, "lunch"));
    search.settle(&state);
    assert_eq!(search.searched(), Searched::Searching, "until the other calendar answers");
    assert_eq!(step(&mut state, DONE, at(12)), Effect::Changed);
    search.settle(&state);
    assert_eq!(search.searched(), Searched::Failed(refused()));
    assert_eq!(state.unread(), &[], "searched again when the person asks");
    assert_eq!(state, synced(at(0)));
}

#[test]
fn a_failed_read_of_another_search_or_of_keeping_in_step_fails_no_search() {
    let mut state = reading_work();
    let (mut search, _) = ask(&mut state, &[HOME], "lunch", at(2));
    search.failed(&EventRead::Matching("dinner".to_owned()), &refused());
    search.failed(&EventRead::Since(at(0)), &refused());
    for (event, now) in [(DONE, at(3)), (DONE, at(4)), (DONE, at(5))] {
        step(&mut state, event, now);
        search.settle(&state);
    }
    assert_eq!(search.searched(), Searched::Done);
}

#[test]
fn a_search_fails_when_the_account_stops_before_it_ends_or_cant_be_asked() {
    let mut state = reading_work();
    let (mut search, _) = ask(&mut state, &[HOME], "lunch", at(2));
    assert!(matches!(step(&mut state, Event::Failed(offline()), at(3)), Effect::Changed));
    search.settle(&state);
    assert_eq!(search.searched(), Searched::Failed(offline()), "its read was let go with the pass");

    for (before, why) in [(paused(100, offline(), 1), offline()), (State::SignedOut, ServerError::NoCredentials)] {
        let mut state = before.clone();
        let (search, effect) = ask(&mut state, &[WORK], "lunch", at(10));
        assert_eq!(effect, Effect::None);
        assert_eq!(state, before);
        assert_eq!(search.searched(), Searched::Failed(why));
    }
}

#[test]
fn a_search_of_no_calendar_is_done_at_once() {
    let mut state = synced(at(0));
    let (search, effect) = ask(&mut state, &[], "lunch", at(10));
    assert_eq!(effect, Effect::None);
    assert_eq!(search.searched(), Searched::Done);
}
