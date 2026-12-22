use jiff::{SignedDuration, Timestamp};
use ore_core::ServerError;
use ore_core::sync::Status;

use super::{
    Adding, Effect, Event, EventRead, FULL_PASS_EVERY, Finding, GLIMPSE, HORIZON, LOOKED_AFTER, Last, Page, Progress,
    Search, Searched, State, step,
};
use crate::busy::{BusyQuery, FreeBusy};
use crate::store::Listing;
use crate::{CalendarId, Window};

const WORK: CalendarId = CalendarId(1);
const HOME: CalendarId = CalendarId(2);

fn at(seconds: i64) -> Timestamp {
    Timestamp::from_second(1_796_428_800 + seconds).unwrap()
}

fn offline() -> ServerError {
    ServerError::Unavailable("No connection.".to_owned())
}

fn refused() -> ServerError {
    ServerError::Refused("Google Calendar no longer has the calendar “Home”.".to_owned())
}

/// The next page of a read of what changed since `sync-1`.
fn page(token: &str) -> Page {
    Page { read: EventRead::Changes("sync-1".to_owned()), token: Some(token.to_owned()) }
}

/// A month before the horizon, `months` back from the one at 0.
fn old_month(months: i64) -> Window {
    let start = at(0) - HORIZON - SignedDuration::from_hours(24 * 31 * months);
    Window::new(start, start + SignedDuration::from_hours(24 * 30))
}

/// Reading `calendar` for the stretch `window` before the horizon, from the page `token` names or
/// its first.
fn read_past(calendar: CalendarId, window: Window, token: Option<&str>) -> Effect {
    let page = Page { read: EventRead::Past(window), token: token.map(str::to_owned) };
    Effect::Read { calendar, page: Some(page) }
}

fn read(calendar: CalendarId, token: Option<&str>) -> Effect {
    Effect::Read { calendar, page: token.map(page) }
}

fn more(token: Option<&str>) -> Event {
    Event::Read(Progress::More { page: token.map(page) })
}

const DONE: Event = Event::Read(Progress::Done);

/// An account whose full pass, started at 0, has listed Work and Home and is reading Work.
fn reading_work() -> State {
    let mut state = State::new(at(0));
    assert_eq!(step(&mut state, Event::Tick, at(0)), Effect::List { hurry: true });
    assert_eq!(state.status(), Status::Checking);
    assert_eq!(step(&mut state, Event::Listed(vec![WORK, HOME]), at(1)), read(WORK, None));
    state
}

/// The rest of a full pass from reading Work, each calendar in one read, ending at `end`.
fn finish(state: &mut State, end: Timestamp) {
    assert_eq!(step(state, DONE, end), read(HOME, None));
    assert_eq!(step(state, DONE, end), Effect::Changed);
}

fn synced(end: Timestamp) -> State {
    State::Resting { next: end + FULL_PASS_EVERY, last: Last::Synced { at: end, skipped: vec![] } }
}

#[test]
fn a_full_pass_reads_the_list_then_each_calendar_page_by_page_and_rests() {
    let mut state = reading_work();
    assert_eq!(step(&mut state, more(Some("page-2")), at(2)), read(WORK, Some("page-2")));
    assert_eq!(step(&mut state, DONE, at(3)), read(HOME, None));
    assert_eq!(step(&mut state, DONE, at(4)), Effect::Changed);
    assert_eq!(state, synced(at(4)));
    assert_eq!(state.status(), Status::Updated(Some(at(4))));
    assert_eq!(state.synced_at(), Some(at(4)));
    assert_eq!(state.next_tick(), Some(at(4) + FULL_PASS_EVERY));

    assert_eq!(step(&mut state, Event::Tick, at(100)), Effect::None, "not due yet");
    assert_eq!(step(&mut state, Event::Tick, at(304)), Effect::List { hurry: true });
}

#[test]
fn a_calendar_first_looked_at_is_read_whole_once_the_others_have_been() {
    let mut state = reading_work();
    // Work's weeks around today are read; Home's next, then the rest of each in turn.
    assert_eq!(step(&mut state, Event::Read(Progress::Later), at(2)), read(HOME, None));
    assert_eq!(step(&mut state, Event::Read(Progress::Later), at(3)), read(WORK, None));
    assert_eq!(step(&mut state, more(Some("page-2")), at(4)), read(WORK, Some("page-2")));
    assert_eq!(step(&mut state, DONE, at(5)), read(HOME, None));
    assert_eq!(step(&mut state, DONE, at(6)), Effect::Changed);
    assert_eq!(state, synced(at(6)));
}

#[test]
fn a_calendar_read_again_from_the_start_is_read_next() {
    let mut state = reading_work();
    assert_eq!(step(&mut state, more(None), at(2)), read(WORK, None), "its token ran out");
    finish(&mut state, at(3));
    assert_eq!(state, synced(at(3)));
}

#[test]
fn an_account_with_no_calendars_rests_once_listed() {
    let mut state = State::new(at(0));
    step(&mut state, Event::Tick, at(0));
    assert_eq!(step(&mut state, Event::Listed(vec![]), at(1)), Effect::Changed);
    assert_eq!(state, synced(at(1)));
}

#[test]
fn a_calendar_that_cant_be_read_lets_the_pass_go_on_and_says_why() {
    let mut state = reading_work();
    assert_eq!(step(&mut state, Event::Failed(refused()), at(2)), read(HOME, None));
    assert_eq!(step(&mut state, DONE, at(3)), Effect::Changed);
    assert_eq!(state.unread(), [(WORK, refused())]);
    assert_eq!(state.status(), Status::Failed(refused()));
    assert_eq!(state.synced_at(), Some(at(3)));
}

#[test]
fn a_list_that_cant_be_read_ends_the_pass() {
    let mut state = State::new(at(0));
    step(&mut state, Event::Tick, at(0));
    let garbled = ServerError::Garbled("Google Calendar sent a calendar Ore couldn’t read.".to_owned());
    assert_eq!(step(&mut state, Event::Failed(garbled.clone()), at(1)), Effect::Changed);
    assert_eq!(
        state,
        State::Resting { next: at(1) + FULL_PASS_EVERY, last: Last::Failed { at: at(1), why: garbled.clone() } }
    );
    assert_eq!(state.status(), Status::Failed(garbled));
    assert_eq!(state.synced_at(), None);
}

#[test]
fn requests_due_between_passes_go_in_a_pass_of_their_own_that_rests_as_before() {
    let mut state = reading_work();
    finish(&mut state, at(10));
    let resting = state.clone();

    assert_eq!(step(&mut state, Event::Due, at(20)), Effect::Perform);
    assert!(matches!(&state, State::Working(pass) if !pass.is_full()));
    assert_eq!(state.status(), Status::Updated(Some(at(10))), "shown as the last full pass left it");
    assert_eq!(state.next_tick(), Some(at(10) + FULL_PASS_EVERY));
    assert_eq!(step(&mut state, Event::Performed, at(21)), Effect::Changed);
    assert_eq!(state, resting);
}

#[test]
fn requests_due_during_a_pass_go_before_its_next_job() {
    let mut state = reading_work();
    assert!(state.heeds_due());
    assert_eq!(step(&mut state, Event::Due, at(2)), Effect::None);
    assert!(!state.heeds_due(), "noted once");
    assert_eq!(step(&mut state, DONE, at(3)), Effect::Perform);
    assert_eq!(step(&mut state, Event::Performed, at(4)), read(HOME, None));
}

#[test]
fn a_full_pass_come_due_during_requests_starts_once_they_are_handed_over() {
    let mut state = reading_work();
    finish(&mut state, at(0));
    assert_eq!(step(&mut state, Event::Due, at(299)), Effect::Perform);
    assert_eq!(step(&mut state, Event::Tick, at(301)), Effect::None);
    assert_eq!(state.next_tick(), None, "the full pass is noted");
    assert_eq!(step(&mut state, Event::Performed, at(302)), Effect::List { hurry: true });
}

#[test]
fn looking_at_the_calendars_brings_a_full_pass_when_the_last_is_old() {
    let mut state = reading_work();
    finish(&mut state, at(10));
    assert_eq!(step(&mut state, Event::Look, at(10) + LOOKED_AFTER - SignedDuration::from_secs(1)), Effect::None);
    assert_eq!(step(&mut state, Event::Look, at(10) + LOOKED_AFTER), Effect::List { hurry: true });

    // Handing over requests, a look notes a full pass for after them.
    let mut state = reading_work();
    finish(&mut state, at(10));
    step(&mut state, Event::Due, at(100));
    assert_eq!(step(&mut state, Event::Look, at(101)), Effect::None);
    assert_eq!(step(&mut state, Event::Performed, at(102)), Effect::List { hurry: true });

    // A full pass under way needs no other.
    let mut state = reading_work();
    assert_eq!(step(&mut state, Event::Look, at(500)), Effect::None);
    finish(&mut state, at(501));
    assert_eq!(state, synced(at(501)));
}

#[test]
fn asking_during_a_pass_that_listed_already_makes_another_after_it() {
    let mut state = reading_work();
    assert_eq!(step(&mut state, Event::Refresh, at(2)), Effect::None);
    assert_eq!(step(&mut state, DONE, at(3)), read(HOME, None));
    assert_eq!(step(&mut state, DONE, at(4)), Effect::List { hurry: true });
    assert_eq!(state, State::Working(super::Pass::full(super::Standing::Answered)));

    // One that has yet to read the list is the pass asked for.
    let mut state = State::new(at(0));
    step(&mut state, Event::Tick, at(0));
    assert_eq!(step(&mut state, Event::Refresh, at(0)), Effect::None);
    step(&mut state, Event::Listed(vec![]), at(1));
    assert_eq!(state, synced(at(1)));
}

#[test]
fn an_invitation_not_on_the_calendars_yet_reads_them_now_unless_the_account_waits() {
    let mut state = synced(at(1));
    assert_eq!(step(&mut state, Event::Invited, at(2)), Effect::List { hurry: true }, "however lately it read them");

    let mut state = reading_work();
    assert_eq!(step(&mut state, Event::Invited, at(2)), Effect::None);
    step(&mut state, DONE, at(3));
    assert_eq!(step(&mut state, DONE, at(4)), Effect::List { hurry: true }, "after the pass that listed already");

    let mut paused = State::Paused { until: at(32), error: offline(), failures: 1 };
    assert_eq!(step(&mut paused, Event::Invited, at(10)), Effect::None, "waits out its pause");
    let mut signed_out = State::SignedOut;
    assert_eq!(step(&mut signed_out, Event::Invited, at(10)), Effect::None);
    assert_eq!(signed_out, State::SignedOut);
}

#[test]
fn a_failure_that_stops_everything_pauses_longer_each_time_in_a_row() {
    let mut state = reading_work();
    assert_eq!(step(&mut state, Event::Failed(offline()), at(2)), Effect::Changed);
    assert_eq!(state, State::Paused { until: at(32), error: offline(), failures: 1 });
    assert_eq!(state.status(), Status::Paused { why: offline(), until: at(32) });
    assert!(!state.heeds_due());
    assert_eq!(step(&mut state, Event::Look, at(40)), Effect::None, "a look asks nothing while paused");

    assert_eq!(step(&mut state, Event::Tick, at(32)), Effect::List { hurry: true });
    assert_eq!(step(&mut state, Event::Failed(offline()), at(33)), Effect::Changed);
    assert_eq!(state, State::Paused { until: at(93), error: offline(), failures: 2 });

    // Once the service answers, the streak is over.
    step(&mut state, Event::Tick, at(93));
    step(&mut state, Event::Listed(vec![WORK]), at(94));
    assert_eq!(step(&mut state, Event::Failed(offline()), at(95)), Effect::Changed);
    assert_eq!(state, State::Paused { until: at(125), error: offline(), failures: 1 });
}

#[test]
fn a_pause_ends_early_when_the_person_asks_or_the_way_may_be_open_again() {
    let mut state = State::Paused { until: at(30), error: offline(), failures: 1 };
    assert_eq!(step(&mut state, Event::Reconnect, at(5)), Effect::List { hurry: true });

    let slowed = ServerError::RateLimited("Google Calendar asked Ore to slow down for a while.".to_owned());
    let mut state = State::Paused { until: at(120), error: slowed, failures: 1 };
    assert_eq!(step(&mut state, Event::Reconnect, at(5)), Effect::None, "the service asked to wait");
    assert_eq!(step(&mut state, Event::Due, at(6)), Effect::None);
    assert_eq!(step(&mut state, Event::Refresh, at(7)), Effect::List { hurry: true });
}

#[test]
fn a_clock_set_back_makes_no_wait_longer_than_it_was_to_be() {
    let mut state = synced(at(3600));
    assert_eq!(step(&mut state, Event::Tick, at(0)), Effect::None);
    assert_eq!(state.next_tick(), Some(at(0) + FULL_PASS_EVERY));

    let mut state = State::Paused { until: at(3630), error: offline(), failures: 1 };
    assert_eq!(step(&mut state, Event::Tick, at(0)), Effect::None);
    assert_eq!(state.next_tick(), Some(at(0) + offline().pause_after(1)));
}

#[test]
fn a_sign_in_turned_down_waits_for_the_person() {
    let turned_down = ServerError::SignInRefused(
        "Google didn’t let Ore see and change this account’s calendars: sign in again, and allow it.".to_owned(),
    );
    let mut state = reading_work();
    step(&mut state, Event::Failed(turned_down.clone()), at(2));
    assert_eq!(state.waits_for_sign_in(), Some(turned_down));
    assert_eq!(state.next_tick(), Some(at(2) + SignedDuration::from_mins(15)));

    let mut state = reading_work();
    assert_eq!(step(&mut state, Event::Failed(ServerError::NoCredentials), at(2)), Effect::Changed);
    assert_eq!(state, State::SignedOut);
    assert_eq!(state.status(), Status::SignedOut);
    assert_eq!(state.next_tick(), None);
    assert_eq!(step(&mut state, Event::Tick, at(1_000)), Effect::None);
    assert_eq!(step(&mut state, Event::Refresh, at(1_001)), Effect::List { hurry: true });
}

#[test]
fn credentials_renewed_while_a_job_with_the_old_ones_is_under_way_are_tried_at_once_when_it_is_turned_down() {
    for turned_down in [ServerError::SignInRefused("Wrong password.".to_owned()), ServerError::NoCredentials] {
        let mut state = reading_work();
        step(&mut state, Event::SignedIn, at(3));
        assert_eq!(step(&mut state, Event::Failed(turned_down.clone()), at(4)), Effect::List { hurry: true });
        assert_eq!(step(&mut state, Event::Failed(turned_down.clone()), at(5)), Effect::Changed, "the new ones");
        assert_eq!(state.waits_for_sign_in(), Some(turned_down));

        assert_eq!(step(&mut state, Event::SignedIn, at(6)), Effect::List { hurry: true }, "it ends the wait");
    }
}

#[test]
fn a_result_that_isnt_the_jobs_own_is_ignored() {
    let mut state = reading_work();
    let before = state.clone();
    assert_eq!(step(&mut state, Event::Performed, at(2)), Effect::None);
    assert_eq!(step(&mut state, Event::Listed(vec![HOME]), at(2)), Effect::None);
    assert_eq!(state, before);

    let mut resting = synced(at(0));
    assert_eq!(step(&mut resting, DONE, at(1)), Effect::None);
    assert_eq!(resting, synced(at(0)));
}

#[test]
fn a_calendars_listing_says_how_it_is_read_and_how_far_once_it_is() {
    let now = at(0);
    let glimpse = EventRead::of(&Listing::Unread, now);
    assert_eq!(glimpse, EventRead::Between(Window::new(now - GLIMPSE.0, now + GLIMPSE.1)));
    assert_eq!(glimpse.listing_after(None), Ok(Some(Listing::Glimpsed)));
    assert_eq!(glimpse.ended(), Progress::Later);

    let whole = EventRead::of(&Listing::Glimpsed, now);
    assert_eq!(whole, EventRead::Since(now - HORIZON));
    let read = Listing::Read { token: "sync-1".to_owned() };
    assert_eq!(whole.listing_after(Some("sync-1".to_owned())), Ok(Some(read.clone())));
    assert!(matches!(whole.listing_after(None), Err(ServerError::Garbled(_))), "a whole read ends with a token");
    assert_eq!(whole.ended(), Progress::Done);

    let changes = EventRead::of(&read, now);
    assert_eq!(changes, EventRead::Changes("sync-1".to_owned()));
    let after = changes.listing_after(Some("sync-2".to_owned()));
    assert_eq!(after, Ok(Some(Listing::Read { token: "sync-2".to_owned() })));

    let past = EventRead::Past(old_month(2));
    assert_eq!(past.listing_after(None), Ok(None), "the stretch leaves how far the calendar is read as it was");
    assert_eq!(past.ended(), Progress::Done);

    let since = at(-1_000);
    assert_eq!(EventRead::of(&Listing::Rereading { since }, now), EventRead::Since(since), "from where it began");
}

#[test]
fn looking_back_between_passes_reads_each_stretch_quietly_and_rests_as_before() {
    let (work, home) = (old_month(2), old_month(5));
    let mut state = synced(at(0));
    let effect = step(&mut state, Event::LookBack(vec![(WORK, work), (HOME, home)]), at(10));
    assert_eq!(effect, read_past(WORK, work, None));
    assert_eq!(state.status(), Status::Updated(Some(at(0))), "the person isn't shown a check");
    assert_eq!(state.looking_back().collect::<Vec<_>>(), vec![(WORK, work), (HOME, home)]);

    let next = Page { read: EventRead::Past(work), token: Some("p2".to_owned()) };
    assert_eq!(
        step(&mut state, Event::Read(Progress::More { page: Some(next) }), at(11)),
        read_past(WORK, work, Some("p2"))
    );
    assert_eq!(step(&mut state, DONE, at(12)), read_past(HOME, home, None));
    assert_eq!(state.looking_back().collect::<Vec<_>>(), vec![(HOME, home)]);
    assert_eq!(step(&mut state, DONE, at(13)), Effect::Changed);
    assert_eq!(state, synced(at(0)));
    assert_eq!(state.looking_back().count(), 0);
}

#[test]
fn looking_back_during_a_pass_reads_after_its_jobs() {
    let stretch = old_month(1);
    let mut state = reading_work();
    assert_eq!(step(&mut state, Event::LookBack(vec![(HOME, stretch)]), at(2)), Effect::None);
    assert_eq!(step(&mut state, DONE, at(3)), read(HOME, None));
    assert_eq!(step(&mut state, DONE, at(4)), read_past(HOME, stretch, None));
    assert_eq!(step(&mut state, DONE, at(5)), Effect::Changed);
    assert_eq!(state, synced(at(5)));
}

#[test]
fn a_stretch_that_cant_be_read_leaves_the_calendar_in_step() {
    let stretch = old_month(3);
    let mut state = reading_work();
    step(&mut state, Event::LookBack(vec![(WORK, stretch)]), at(2));
    assert_eq!(step(&mut state, DONE, at(3)), read(HOME, None));
    assert_eq!(step(&mut state, DONE, at(4)), read_past(WORK, stretch, None));
    assert_eq!(step(&mut state, Event::Failed(refused()), at(5)), Effect::Changed);
    assert_eq!(state.unread(), &[], "asked again when the person goes back to it");
    assert_eq!(state, synced(at(5)));
}

#[test]
fn nothing_is_looked_back_on_while_paused_or_signed_out_or_asked_for() {
    let stretch = vec![(WORK, old_month(1))];
    let paused = State::Paused { until: at(100), error: offline(), failures: 1 };
    for before in [paused, State::SignedOut] {
        let mut state = before.clone();
        assert_eq!(step(&mut state, Event::LookBack(stretch.clone()), at(10)), Effect::None);
        assert_eq!(state, before);
        assert_eq!(state.looking_back().count(), 0);
    }
    let mut resting = synced(at(0));
    assert_eq!(step(&mut resting, Event::LookBack(Vec::new()), at(10)), Effect::None);
    assert_eq!(resting, synced(at(0)));
}

/// Searching `calendar`'s service for `words`, from the first page.
fn read_matching(calendar: CalendarId, words: &str) -> Effect {
    Effect::Read { calendar, page: Some(Page { read: EventRead::Matching(words.to_owned()), token: None }) }
}

/// Asks for `words` on each of `calendars` in `state` at `now`: the search that follows it, and
/// what the step asked.
fn ask(state: &mut State, calendars: &[CalendarId], words: &str, now: Timestamp) -> (Search, Effect) {
    let mut search = Search::new(vec![words.to_owned()]);
    let searches = calendars.iter().map(|calendar| (*calendar, words.to_owned())).collect();
    let effect = step(state, Event::Search(searches), now);
    search.settle(state);
    (search, effect)
}

#[test]
fn a_search_between_passes_reads_each_calendar_quietly_and_rests_as_before() {
    let mut state = synced(at(0));
    let (mut search, effect) = ask(&mut state, &[WORK, HOME], "lunch", at(10));
    assert_eq!(effect, read_matching(WORK, "lunch"));
    assert_eq!(state.status(), Status::Updated(Some(at(0))), "the person isn't shown a check");
    assert_eq!(state.searching().collect::<Vec<_>>(), vec![(WORK, "lunch"), (HOME, "lunch")]);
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
    assert_eq!(state.searching().collect::<Vec<_>>(), vec![(HOME, "dinner")]);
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

    let paused = State::Paused { until: at(100), error: offline(), failures: 1 };
    for (before, why) in [(paused, offline()), (State::SignedOut, ServerError::NoCredentials)] {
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

const TEAM: CalendarId = CalendarId(3);

/// Adding the calendar known by `remote`.
fn subscribe(remote: &str) -> Effect {
    Effect::Subscribe { remote: remote.to_owned() }
}

/// Asks for the calendar known by `remote` on the list in `state` at `now`: the adding that follows
/// it, and what the step asked.
fn add(state: &mut State, remote: &str, now: Timestamp) -> (Adding, Effect) {
    let mut adding = Adding::new(remote.to_owned());
    let effect = step(state, Event::Subscribe(remote.to_owned()), now);
    adding.settle(state);
    (adding, effect)
}

#[test]
fn a_calendar_added_between_passes_is_read_first_then_the_account_rests_as_before() {
    let mut state = synced(at(0));
    let (mut adding, effect) = add(&mut state, "team@example.com", at(10));
    assert_eq!(effect, subscribe("team@example.com"));
    assert_eq!(state.status(), Status::Updated(Some(at(0))), "the person isn't shown a check");
    assert_eq!(state.subscribing().collect::<Vec<_>>(), vec!["team@example.com"]);
    assert_eq!(adding.ended(), None);

    adding.answered(Ok(TEAM));
    assert_eq!(step(&mut state, Event::Subscribed(Some(TEAM)), at(11)), read(TEAM, None));
    assert_eq!(adding.ended(), Some(&Ok(TEAM)));
    assert_eq!(step(&mut state, Event::Read(Progress::Later), at(12)), read(TEAM, None), "then the rest of it");
    assert_eq!(step(&mut state, DONE, at(13)), Effect::Changed);
    assert_eq!(state, synced(at(0)));
}

#[test]
fn a_calendar_added_that_doesnt_show_is_left_unread() {
    let mut state = synced(at(0));
    add(&mut state, "team@example.com", at(10));
    assert_eq!(step(&mut state, Event::Subscribed(None), at(11)), Effect::Changed);
    assert_eq!(state, synced(at(0)));
}

#[test]
fn calendars_added_during_a_pass_come_after_its_job_in_the_order_asked() {
    let mut state = reading_work();
    assert_eq!(add(&mut state, "team@example.com", at(2)).1, Effect::None);
    assert_eq!(add(&mut state, "lunch@example.com", at(3)).1, Effect::None);
    assert_eq!(state.subscribing().collect::<Vec<_>>(), vec!["team@example.com", "lunch@example.com"]);
    assert_eq!(step(&mut state, DONE, at(4)), subscribe("team@example.com"));
    assert_eq!(step(&mut state, Event::Subscribed(Some(TEAM)), at(5)), read(TEAM, None));
    assert_eq!(step(&mut state, DONE, at(6)), subscribe("lunch@example.com"));
    assert_eq!(step(&mut state, Event::Failed(refused()), at(7)), read(HOME, None));
    assert_eq!(step(&mut state, DONE, at(8)), Effect::Changed);
    assert_eq!(state, synced(at(8)), "a calendar not added leaves the others in step");
}

#[test]
fn a_calendar_added_while_paused_is_tried_first_in_the_full_pass_it_brings() {
    let mut state = State::Paused { until: at(100), error: offline(), failures: 2 };
    let (_, effect) = add(&mut state, "team@example.com", at(10));
    assert_eq!(effect, subscribe("team@example.com"));
    assert_eq!(state.status(), Status::Checking);
    assert_eq!(step(&mut state, Event::Refresh, at(11)), Effect::None, "the pass makes the one asked for");
    assert_eq!(step(&mut state, Event::Failed(offline()), at(12)), Effect::Changed);
    assert!(matches!(state, State::Paused { failures: 3, .. }), "the same failure again pauses longer");

    let (_, effect) = add(&mut state, "team@example.com", at(20));
    assert_eq!(effect, subscribe("team@example.com"));
    assert_eq!(step(&mut state, Event::Subscribed(Some(TEAM)), at(21)), read(TEAM, None));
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
    step(&mut state, Event::Search(vec![(HOME, "lunch".to_owned())]), at(1));
    let garbled = ServerError::Garbled("Google Calendar sent a calendar Ore couldn’t read.".to_owned());
    assert_eq!(step(&mut state, Event::Failed(garbled.clone()), at(2)), subscribe("team@example.com"));
    adding.settle(&state);
    assert_eq!(adding.ended(), None, "still to be asked");
    assert_eq!(state.status(), Status::Failed(garbled.clone()), "as the pass left it");
    assert_eq!(step(&mut state, Event::Failed(refused()), at(3)), read_matching(HOME, "lunch"));
    assert_eq!(step(&mut state, DONE, at(4)), Effect::Changed);
    assert_eq!(state, State::Resting { next: at(2) + FULL_PASS_EVERY, last: Last::Failed { at: at(2), why: garbled } });
}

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
    let paused = State::Paused { until: at(100), error: offline(), failures: 1 };
    for (mut state, why) in [(paused, offline()), (State::SignedOut, ServerError::NoCredentials)] {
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
