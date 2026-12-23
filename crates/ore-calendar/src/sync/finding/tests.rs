use jiff::Timestamp;
use ore_core::ServerError;
use ore_core::sync::Status;

use super::Finding;
use crate::Window;
use crate::busy::{BusyQuery, FreeBusy};
use crate::sync::tests::{DONE, HOME, at, offline, paused, read, reading_work, refused, synced};
use crate::sync::{Effect, Event, State, step};

/// Asking when Ploy and Mika are busy over the hour `hour`.
fn busy_query(hour: i64) -> BusyQuery {
    let people = vec!["ploy@example.com".to_owned(), "mika@example.com".to_owned()];
    BusyQuery { people, window: Window::new(at(hour * 3_600), at((hour + 1) * 3_600)) }
}

/// Asks `query` in `state` at `now`: the finding that follows it, and what the step asked.
fn find(state: &mut State, query: &BusyQuery, now: Timestamp) -> (Finding, Effect) {
    let mut finding = Finding::new(query.clone());
    let effect = step(state, Event::FindBusy(query.clone()), now);
    finding.settle(state);
    (finding, effect)
}

fn find_busy(query: &BusyQuery) -> Effect {
    Effect::FindBusy { query: query.clone() }
}

#[test]
fn people_asked_about_between_passes_are_asked_in_a_pass_of_their_own_that_rests_as_before() {
    let mut state = synced(at(0));
    let query = busy_query(9);
    let (mut finding, effect) = find(&mut state, &query, at(10));
    assert_eq!(effect, find_busy(&query));
    assert_eq!(state.status(), Status::Updated(Some(at(0))), "the person isn't shown a check");
    assert_eq!(state.finding_busy().collect::<Vec<_>>(), vec![&query]);
    assert_eq!(finding.ended(), None);

    let busy = [("ploy@example.com".to_owned(), FreeBusy::Unknown)].into_iter().collect();
    finding.answered(Ok(busy));
    assert_eq!(step(&mut state, Event::FoundBusy, at(11)), Effect::Changed);
    assert!(finding.ended().is_some_and(Result::is_ok));
    assert_eq!(state, synced(at(0)));
}

#[test]
fn people_asked_about_during_a_pass_come_after_its_job_in_place_of_those_asked_before() {
    let mut state = reading_work();
    let (earlier, later) = (busy_query(9), busy_query(10));
    assert_eq!(find(&mut state, &earlier, at(2)).1, Effect::None);
    assert_eq!(find(&mut state, &later, at(3)).1, Effect::None);
    assert_eq!(state.finding_busy().collect::<Vec<_>>(), vec![&later], "the person moved on from the first");
    assert_eq!(step(&mut state, DONE, at(4)), find_busy(&later));
    assert_eq!(step(&mut state, Event::Failed(refused()), at(5)), read(HOME, None), "the pass goes on");
    assert_eq!(step(&mut state, DONE, at(6)), Effect::Changed);
    assert_eq!(state, synced(at(6)), "nobody's time shown leaves the calendars in step");
}

#[test]
fn a_question_under_way_is_answered_before_the_one_asked_after_it() {
    let mut state = synced(at(0));
    let (earlier, later) = (busy_query(9), busy_query(10));
    find(&mut state, &earlier, at(1));
    find(&mut state, &later, at(2));
    assert_eq!(step(&mut state, Event::FoundBusy, at(3)), find_busy(&later));
    assert_eq!(step(&mut state, Event::FoundBusy, at(4)), Effect::Changed);
    assert_eq!(state, synced(at(0)));
}

#[test]
fn nobody_is_asked_about_while_paused_or_signed_out() {
    for (mut state, why) in [(paused(100, offline(), 1), offline()), (State::SignedOut, ServerError::NoCredentials)] {
        let before = state.clone();
        let (finding, effect) = find(&mut state, &busy_query(9), at(10));
        assert_eq!(effect, Effect::None);
        assert_eq!(state, before, "a question doesn't end a pause");
        assert_eq!(finding.ended(), Some(&Err(why)));
    }
}

#[test]
fn a_question_fails_when_the_account_stops_before_its_service_is_asked() {
    let mut state = reading_work();
    let query = busy_query(9);
    let (mut finding, _) = find(&mut state, &query, at(2));
    assert_eq!(step(&mut state, Event::Failed(offline()), at(3)), Effect::Changed);
    finding.settle(&state);
    assert_eq!(finding.ended(), Some(&Err(offline())));
    finding.answered(Ok(Default::default()));
    assert_eq!(finding.ended(), Some(&Err(offline())), "it ended once");
}

#[test]
fn a_question_goes_on_after_a_pass_that_ends_short() {
    let mut state = State::new(at(0));
    step(&mut state, Event::Tick, at(0));
    let query = busy_query(9);
    let (mut finding, _) = find(&mut state, &query, at(1));
    assert_eq!(step(&mut state, Event::Failed(refused()), at(2)), find_busy(&query));
    finding.settle(&state);
    assert_eq!(finding.ended(), None, "still to be asked");
    assert_eq!(step(&mut state, Event::FoundBusy, at(3)), Effect::Changed);
}
