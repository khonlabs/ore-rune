use jiff::{SignedDuration, Timestamp};
use ore_core::ServerError;
use ore_core::sync::{FULL_PASS_EVERY, Last, Order, READ_AGAIN_AFTER, Status, TRY_AGAIN_AFTER, step};

use super::{
    Answer, Ask, CalendarTask, Effect, Event, EventRead, GLIMPSE, HORIZON, LOOKED_AFTER, Page, Progress, State,
    looking_back,
};
use crate::store::Listing;
use crate::{CalendarId, Window};

mod at_random;

pub(super) const WORK: CalendarId = CalendarId(1);
pub(super) const HOME: CalendarId = CalendarId(2);

pub(super) fn at(seconds: i64) -> Timestamp {
    Timestamp::from_second(1_796_428_800 + seconds).unwrap()
}

pub(super) fn offline() -> ServerError {
    ServerError::Unavailable("No connection.".to_owned())
}

pub(super) fn refused() -> ServerError {
    ServerError::Refused("Google Calendar no longer has the calendar “Home”.".to_owned())
}

/// Paused until `until` by `error`, the `failures`th like it in a row, before a pass that hands over
/// first.
pub(super) fn paused(until: i64, error: ServerError, failures: u32) -> State {
    paused_reading(&[], until, error, failures)
}

/// [`paused`], the calendars `failing` having failed to be read lately.
fn paused_reading(failing: &[CalendarId], until: i64, error: ServerError, failures: u32) -> State {
    let since = at(until) - error.pause_after(failures);
    let failing = failing.to_vec();
    State::Paused { since, until: at(until), error, failures, order: Order::HandOverFirst, failing }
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
    Effect::Do(CalendarTask::Read { calendar, page: Some(page) })
}

pub(super) fn read(calendar: CalendarId, token: Option<&str>) -> Effect {
    Effect::Do(CalendarTask::Read { calendar, page: token.map(page) })
}

fn more(token: Option<&str>) -> Event {
    Event::Did(Answer::Read(Progress::More { page: token.map(page) }))
}

pub(super) const DONE: Event = Event::Did(Answer::Read(Progress::Done));

/// An account whose full pass, started at 0, has listed Work and Home and is reading Work.
pub(super) fn reading_work() -> State {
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

pub(super) fn synced(end: Timestamp) -> State {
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
    assert_eq!(step(&mut state, Event::Did(Answer::Read(Progress::Later)), at(2)), read(HOME, None));
    assert_eq!(step(&mut state, Event::Did(Answer::Read(Progress::Later)), at(3)), read(WORK, None));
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
    assert!(matches!(&state, State::Working { pass, .. } if !pass.is_full()));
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
fn looking_at_the_calendars_reads_what_changed_in_a_pass_nobody_is_shown() {
    let mut state = reading_work();
    finish(&mut state, at(10));
    let resting = state.clone();
    assert_eq!(step(&mut state, Event::Asked(Ask::Look), at(12)), Effect::List { hurry: false });
    assert_eq!(state.status(), Status::Updated(Some(at(10))), "shown as the last full pass left it");
    assert_eq!(step(&mut state, Event::Asked(Ask::Look), at(13)), Effect::None, "one look at a time");
    assert_eq!(step(&mut state, Event::Listed(vec![WORK, HOME]), at(14)), read(WORK, None));
    finish(&mut state, at(15));
    assert_eq!(state, resting, "the next full pass comes when it was to");

    // Handing over changes, a look comes after them.
    step(&mut state, Event::Due, at(100));
    assert_eq!(step(&mut state, Event::Asked(Ask::Look), at(101)), Effect::None);
    assert_eq!(step(&mut state, Event::Performed, at(102)), Effect::List { hurry: false });

    // A full pass under way needs none.
    let mut state = reading_work();
    assert_eq!(step(&mut state, Event::Asked(Ask::Look), at(500)), Effect::None);
    finish(&mut state, at(501));
    assert_eq!(state, synced(at(501)));
}

#[test]
fn a_calendar_a_look_cant_read_is_said_and_one_it_can_again_no_longer() {
    let mut state = synced(at(10));
    step(&mut state, Event::Asked(Ask::Look), at(20));
    step(&mut state, Event::Listed(vec![WORK, HOME]), at(21));
    step(&mut state, Event::Failed(refused()), at(22));
    step(&mut state, DONE, at(23));
    assert_eq!(state.unread(), [(WORK, refused())]);
    step(&mut state, Event::Asked(Ask::Look), at(35));
    step(&mut state, Event::Listed(vec![WORK, HOME]), at(36));
    finish(&mut state, at(37));
    assert_eq!(state.status(), Status::Updated(Some(at(10))));
}

#[test]
fn looking_after_a_full_pass_that_failed_brings_another_once_it_is_old() {
    let mut state = State::new(at(0));
    step(&mut state, Event::Tick, at(0));
    step(&mut state, Event::Failed(refused()), at(10));
    let (soon, later) = (at(10) + LOOKED_AFTER - SignedDuration::from_secs(1), at(10) + LOOKED_AFTER);
    assert_eq!(step(&mut state, Event::Asked(Ask::Look), soon), Effect::None);
    assert_eq!(step(&mut state, Event::Asked(Ask::Look), later), Effect::List { hurry: true });
}

#[test]
fn asking_during_a_pass_that_listed_already_makes_another_after_it() {
    let mut state = reading_work();
    assert_eq!(step(&mut state, Event::Refresh, at(2)), Effect::None);
    assert_eq!(step(&mut state, DONE, at(3)), read(HOME, None));
    assert_eq!(step(&mut state, DONE, at(4)), Effect::List { hurry: true });
    assert!(matches!(&state, State::Working { pass, .. } if pass.is_full()));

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
    assert_eq!(
        step(&mut state, Event::Asked(Ask::Invited), at(2)),
        Effect::List { hurry: true },
        "however lately it read them"
    );

    let mut state = reading_work();
    assert_eq!(step(&mut state, Event::Asked(Ask::Invited), at(2)), Effect::None);
    step(&mut state, DONE, at(3));
    assert_eq!(step(&mut state, DONE, at(4)), Effect::List { hurry: true }, "after the pass that listed already");

    let mut waiting = paused(32, offline(), 1);
    assert_eq!(step(&mut waiting, Event::Asked(Ask::Invited), at(10)), Effect::None, "waits out its pause");
    let mut signed_out = State::SignedOut;
    assert_eq!(step(&mut signed_out, Event::Asked(Ask::Invited), at(10)), Effect::None);
    assert_eq!(signed_out, State::SignedOut);
}

#[test]
fn a_failure_that_stops_everything_pauses_longer_each_time_in_a_row() {
    let mut state = reading_work();
    assert_eq!(step(&mut state, Event::Failed(offline()), at(2)), Effect::Changed);
    assert_eq!(state, paused_reading(&[WORK], 32, offline(), 1));
    assert_eq!(state.status(), Status::Paused { why: offline(), until: at(32) });
    assert!(!state.heeds_due());
    assert_eq!(step(&mut state, Event::Asked(Ask::Look), at(40)), Effect::None, "a look asks nothing while paused");

    assert_eq!(step(&mut state, Event::Tick, at(32)), Effect::List { hurry: true });
    assert_eq!(step(&mut state, Event::Failed(offline()), at(33)), Effect::Changed);
    assert_eq!(state, paused_reading(&[WORK], 93, offline(), 2));

    // Once the service answers, the streak is over.
    step(&mut state, Event::Tick, at(93));
    step(&mut state, Event::Listed(vec![HOME]), at(94));
    assert_eq!(step(&mut state, Event::Failed(offline()), at(95)), Effect::Changed);
    assert_eq!(state, paused_reading(&[WORK, HOME], 125, offline(), 1));
}

#[test]
fn a_pause_the_service_asked_for_ends_early_only_when_the_person_asks() {
    let slowed = ServerError::RateLimited("Google Calendar asked Ore to slow down for a while.".to_owned());
    let mut state = paused(120, slowed, 1);
    assert_eq!(step(&mut state, Event::Reconnect, at(5)), Effect::None);
    assert_eq!(step(&mut state, Event::Due, at(6)), Effect::None);
    assert_eq!(step(&mut state, Event::Refresh, at(7)), Effect::List { hurry: true });
}

#[test]
fn the_way_opening_again_starts_the_count_of_failures_afresh() {
    // However long the way was closed, the service is tried soon once it opens.
    let mut state = paused(600, offline(), 6);
    assert_eq!(step(&mut state, Event::Reconnect, at(300)), Effect::List { hurry: true });
    assert_eq!(step(&mut state, Event::Failed(offline()), at(301)), Effect::Changed);
    assert_eq!(state, paused(331, offline(), 1));
}

#[test]
fn a_failure_on_the_way_that_closed_is_tried_again_soon_on_the_way_there_is() {
    // The network comes back while the job asked over the one that went is still waiting.
    let mut state = reading_work();
    assert_eq!(step(&mut state, Event::Reconnect, at(10)), Effect::None);
    assert_eq!(step(&mut state, Event::Failed(offline()), at(12)), Effect::Changed);
    assert_eq!(state.next_tick(), Some(at(12) + TRY_AGAIN_AFTER));
    assert_eq!(step(&mut state, Event::Tick, at(17)), Effect::List { hurry: true });
    assert_eq!(step(&mut state, Event::Failed(offline()), at(18)), Effect::Changed);
    assert_eq!(state, paused_reading(&[WORK], 48, offline(), 1), "the first failure on the way there is now");

    // Coming back over and over, it has a service that is down tried no oftener.
    assert_eq!(step(&mut state, Event::Reconnect, at(19)), Effect::Changed);
    assert_eq!(state.next_tick(), Some(at(18) + TRY_AGAIN_AFTER));
    assert_eq!(step(&mut state, Event::Reconnect, at(20)), Effect::Changed);
    assert_eq!(state.next_tick(), Some(at(18) + TRY_AGAIN_AFTER));
}

#[test]
fn a_change_the_service_keeps_failing_at_never_keeps_the_calendars_from_being_read() {
    let mut state = synced(at(0));
    assert_eq!(step(&mut state, Event::Due, at(10)), Effect::Perform);
    assert_eq!(step(&mut state, Event::Failed(offline()), at(11)), Effect::Changed);
    for turn in 0..3 {
        let now = state.next_tick().unwrap();
        // The change keeps its own wait: every pass made it due at once, it would always go first.
        assert_eq!(step(&mut state, Event::Tick, now), Effect::List { hurry: false });
        step(&mut state, Event::Due, now);
        assert_eq!(step(&mut state, Event::Listed(vec![WORK, HOME]), now), read(WORK, None), "turn {turn}");
        assert_eq!(step(&mut state, DONE, now), read(HOME, None));
        assert_eq!(step(&mut state, DONE, now), Effect::Perform);
        assert_eq!(step(&mut state, Event::Failed(offline()), now), Effect::Changed);
        assert!(matches!(state, State::Paused { order: Order::ReadFirst, .. }));
    }
    // The person asking has it tried at once, still after what they are to see.
    let now = at(3_600);
    assert_eq!(step(&mut state, Event::Refresh, now), Effect::List { hurry: true });
    step(&mut state, Event::Due, now);
    assert_eq!(step(&mut state, Event::Listed(vec![WORK]), now), read(WORK, None));
    assert_eq!(step(&mut state, DONE, now), Effect::Perform);
    assert_eq!(step(&mut state, Event::Performed, now), Effect::Changed);
    assert_eq!(state, synced(now));
}

#[test]
fn an_account_whose_worker_stopped_reads_first_and_hands_over_last() {
    let mut state = State::restarted(offline(), at(0));
    assert_eq!(state.next_tick(), Some(at(0)));
    assert_eq!(step(&mut state, Event::Refresh, at(0)), Effect::List { hurry: true }, "what waits is due with it");
    step(&mut state, Event::Due, at(1));
    assert_eq!(step(&mut state, Event::Listed(vec![WORK]), at(1)), read(WORK, None));
    assert_eq!(step(&mut state, DONE, at(2)), Effect::Perform);
    assert_eq!(step(&mut state, Event::Performed, at(3)), Effect::Changed);
    step(&mut state, Event::Refresh, at(4));
    step(&mut state, Event::Due, at(4));
    assert_eq!(step(&mut state, Event::Listed(vec![WORK]), at(5)), Effect::Perform, "handed over first again");
}

#[test]
fn a_calendar_out_of_reach_time_after_time_never_keeps_the_others_from_being_read() {
    let mut state = reading_work();
    assert_eq!(step(&mut state, Event::Failed(offline()), at(2)), Effect::Changed, "perhaps the way is closed");
    assert_eq!(state.next_tick(), Some(at(32)));
    step(&mut state, Event::Tick, at(32));
    assert_eq!(step(&mut state, Event::Listed(vec![WORK, HOME]), at(33)), read(WORK, None));
    assert_eq!(step(&mut state, Event::Failed(offline()), at(34)), read(HOME, None), "the service answered since");
    assert_eq!(step(&mut state, DONE, at(35)), Effect::Changed);
    assert_eq!(state.unread(), [(WORK, offline())]);
    assert_eq!(state.next_tick(), Some(at(35) + FULL_PASS_EVERY));

    let next = at(35) + FULL_PASS_EVERY;
    step(&mut state, Event::Tick, next);
    step(&mut state, Event::Listed(vec![WORK, HOME]), next);
    assert_eq!(step(&mut state, Event::Failed(offline()), next), read(HOME, None), "nor does the next pass stop");
    assert_eq!(step(&mut state, Event::Failed(offline()), next), Effect::Changed, "but for one that was read");
    assert!(matches!(state, State::Paused { .. }), "{state:?}");
}

#[test]
fn a_clock_set_back_makes_no_wait_longer_than_it_was_to_be() {
    let mut state = synced(at(3600));
    assert_eq!(step(&mut state, Event::Tick, at(0)), Effect::None);
    assert_eq!(state.next_tick(), Some(at(0) + FULL_PASS_EVERY));

    let mut state = paused(3630, offline(), 1);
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
fn a_calendar_shown_for_the_first_time_is_read_next_unless_the_pass_reads_it() {
    let mut state = synced(at(0));
    assert_eq!(step(&mut state, Event::Asked(Ask::Shown(vec![WORK])), at(10)), read(WORK, None));
    assert_eq!(state.status(), Status::Updated(Some(at(0))), "the person isn't shown a check");
    assert_eq!(step(&mut state, Event::Did(Answer::Read(Progress::Later)), at(11)), read(WORK, None), "the rest of it");
    assert_eq!(step(&mut state, DONE, at(12)), Effect::Changed);
    assert_eq!(state, synced(at(0)));

    let other = CalendarId(3);
    let mut state = reading_work();
    assert_eq!(step(&mut state, Event::Asked(Ask::Shown(vec![WORK, HOME, other])), at(2)), Effect::None);
    assert_eq!(step(&mut state, DONE, at(3)), read(other, None), "before what was read before");
    assert_eq!(step(&mut state, DONE, at(4)), read(HOME, None));
    assert_eq!(step(&mut state, DONE, at(5)), Effect::Changed, "each once");

    let mut state = State::new(at(0));
    step(&mut state, Event::Tick, at(0));
    step(&mut state, Event::Asked(Ask::Shown(vec![WORK])), at(1));
    assert_eq!(step(&mut state, Event::Listed(vec![WORK]), at(2)), read(WORK, None), "as the list gives it");
    assert_eq!(step(&mut state, DONE, at(3)), Effect::Changed);
}

#[test]
fn a_calendar_shown_that_cant_be_read_is_told_and_read_again_soon() {
    let mut state = synced(at(0));
    assert_eq!(step(&mut state, Event::Asked(Ask::Shown(vec![HOME])), at(10)), read(HOME, None));
    assert_eq!(step(&mut state, Event::Failed(refused()), at(11)), Effect::Changed);
    assert_eq!(state.unread(), [(HOME, refused())]);
    assert_eq!(state.next_tick(), Some(at(11) + READ_AGAIN_AFTER));
}

#[test]
fn looking_back_between_passes_reads_each_stretch_quietly_and_rests_as_before() {
    let (work, home) = (old_month(2), old_month(5));
    let mut state = synced(at(0));
    let effect = step(&mut state, Event::Asked(Ask::LookBack(vec![(WORK, work), (HOME, home)])), at(10));
    assert_eq!(effect, read_past(WORK, work, None));
    assert_eq!(state.status(), Status::Updated(Some(at(0))), "the person isn't shown a check");
    assert_eq!(looking_back(&state).collect::<Vec<_>>(), vec![(WORK, work), (HOME, home)]);

    let next = Page { read: EventRead::Past(work), token: Some("p2".to_owned()) };
    assert_eq!(
        step(&mut state, Event::Did(Answer::Read(Progress::More { page: Some(next) })), at(11)),
        read_past(WORK, work, Some("p2"))
    );
    assert_eq!(step(&mut state, DONE, at(12)), read_past(HOME, home, None));
    assert_eq!(looking_back(&state).collect::<Vec<_>>(), vec![(HOME, home)]);
    assert_eq!(step(&mut state, DONE, at(13)), Effect::Changed);
    assert_eq!(state, synced(at(0)));
    assert_eq!(looking_back(&state).count(), 0);
}

#[test]
fn looking_back_during_a_pass_reads_after_its_jobs() {
    let stretch = old_month(1);
    let mut state = reading_work();
    assert_eq!(step(&mut state, Event::Asked(Ask::LookBack(vec![(HOME, stretch)])), at(2)), Effect::None);
    assert_eq!(step(&mut state, DONE, at(3)), read(HOME, None));
    assert_eq!(step(&mut state, DONE, at(4)), read_past(HOME, stretch, None));
    assert_eq!(step(&mut state, DONE, at(5)), Effect::Changed);
    assert_eq!(state, synced(at(5)));
}

#[test]
fn a_stretch_that_cant_be_read_leaves_the_calendar_in_step() {
    let stretch = old_month(3);
    let mut state = reading_work();
    step(&mut state, Event::Asked(Ask::LookBack(vec![(WORK, stretch)])), at(2));
    assert_eq!(step(&mut state, DONE, at(3)), read(HOME, None));
    assert_eq!(step(&mut state, DONE, at(4)), read_past(WORK, stretch, None));
    assert_eq!(step(&mut state, Event::Failed(refused()), at(5)), Effect::Changed);
    assert_eq!(state.unread(), &[], "asked again when the person goes back to it");
    assert_eq!(state, synced(at(5)));
}

#[test]
fn nothing_is_looked_back_on_while_paused_or_signed_out_or_asked_for() {
    let stretch = vec![(WORK, old_month(1))];
    for before in [paused(100, offline(), 1), State::SignedOut] {
        let mut state = before.clone();
        assert_eq!(step(&mut state, Event::Asked(Ask::LookBack(stretch.clone())), at(10)), Effect::None);
        assert_eq!(state, before);
        assert_eq!(looking_back(&state).count(), 0);
    }
    let mut resting = synced(at(0));
    assert_eq!(step(&mut resting, Event::Asked(Ask::LookBack(Vec::new())), at(10)), Effect::None);
    assert_eq!(resting, synced(at(0)));
}
