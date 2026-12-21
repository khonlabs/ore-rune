use jiff::{SignedDuration, Timestamp};

use super::{Effect, Event, FULL_PASS_EVERY, Last, ServerError, State, Status, step};
use crate::{RemoteMailboxId, SyncScope};

fn at(seconds: i64) -> Timestamp {
    Timestamp::from_second(1_796_428_800 + seconds).unwrap()
}

fn inbox() -> SyncScope {
    SyncScope::Mailbox(RemoteMailboxId::new("INBOX"))
}

fn archive() -> SyncScope {
    SyncScope::Mailbox(RemoteMailboxId::new("Archive"))
}

fn offline() -> ServerError {
    ServerError::Unavailable("No connection.".to_owned())
}

fn refused() -> ServerError {
    ServerError::Refused("No such mailbox.".to_owned())
}

/// An account whose full pass, started at 0, has listed INBOX and Archive and is reading INBOX.
fn reading_inbox() -> State {
    let mut state = State::new(at(0));
    assert_eq!(step(&mut state, Event::Tick, at(0)), Effect::List { hurry: true });
    assert_eq!(step(&mut state, Event::Listed(vec![inbox(), archive()]), at(1)), Effect::Sync(inbox()));
    state
}

/// The rest of a full pass, from reading INBOX: what each scope's last change set asks, then
/// the pass ending at `end`.
fn finish(state: &mut State, end: Timestamp) {
    assert_eq!(step(state, Event::Synced { more: false }, end), Effect::Sync(archive()));
    assert_eq!(step(state, Event::Synced { more: false }, end), Effect::Changed);
}

fn paused(error: ServerError, failures: u32) -> State {
    State::Paused { until: at(30), error, failures }
}

#[test]
fn a_full_pass_lists_the_mailboxes_then_reads_each_scope_in_turn_and_rests() {
    let mut state = reading_inbox();
    assert_eq!(step(&mut state, Event::Synced { more: true }, at(2)), Effect::Sync(inbox()));
    assert_eq!(step(&mut state, Event::Synced { more: false }, at(3)), Effect::Sync(archive()));
    assert_eq!(step(&mut state, Event::Synced { more: false }, at(4)), Effect::Changed);
    assert_eq!(
        state,
        State::Resting { next: at(4) + FULL_PASS_EVERY, last: Last::Synced { at: at(4), skipped: vec![] } }
    );
    assert_eq!(state.next_tick(), Some(at(4) + FULL_PASS_EVERY));

    assert_eq!(step(&mut state, Event::Tick, at(100)), Effect::None, "not due yet");
    assert_eq!(step(&mut state, Event::Tick, at(304)), Effect::List { hurry: true });
}

#[test]
fn a_server_read_as_one_scope_with_nothing_listed_rests_once_listed() {
    let mut state = State::new(at(0));
    step(&mut state, Event::Tick, at(0));
    assert_eq!(step(&mut state, Event::Listed(vec![]), at(1)), Effect::Changed);
    assert!(matches!(state, State::Resting { last: Last::Synced { .. }, .. }));
}

#[test]
fn requests_due_between_passes_go_in_a_pass_of_their_own_that_rests_as_before() {
    let mut state = reading_inbox();
    finish(&mut state, at(10));
    let resting = state.clone();

    assert_eq!(step(&mut state, Event::Due, at(20)), Effect::Perform);
    assert!(matches!(&state, State::Working(pass) if !pass.is_full()));
    assert_eq!(state.next_tick(), Some(at(10) + FULL_PASS_EVERY), "the full pass stays due when it was");
    assert_eq!(step(&mut state, Event::Performed, at(21)), Effect::Changed);
    assert_eq!(state, resting);
}

#[test]
fn requests_that_come_due_in_a_full_pass_go_before_its_next_job() {
    let mut state = reading_inbox();
    assert_eq!(step(&mut state, Event::Due, at(2)), Effect::None);
    assert_eq!(step(&mut state, Event::Synced { more: true }, at(3)), Effect::Perform);
    assert_eq!(step(&mut state, Event::Performed, at(4)), Effect::Sync(inbox()), "INBOX had more to read");
    assert_eq!(step(&mut state, Event::Due, at(5)), Effect::None);
    assert_eq!(step(&mut state, Event::Synced { more: false }, at(6)), Effect::Perform);
    assert_eq!(step(&mut state, Event::Performed, at(7)), Effect::Sync(archive()));

    assert_eq!(step(&mut state, Event::Due, at(8)), Effect::None);
    assert_eq!(step(&mut state, Event::Synced { more: false }, at(9)), Effect::Perform, "the last job too");
    assert_eq!(step(&mut state, Event::Performed, at(10)), Effect::Changed);
}

#[test]
fn requests_coming_due_are_heeded_until_noted_and_never_while_stopped() {
    let mut state = State::new(at(0));
    assert!(state.heeds_due());
    step(&mut state, Event::Tick, at(0));
    assert!(state.heeds_due());
    step(&mut state, Event::Due, at(0));
    assert!(!state.heeds_due(), "noted: the pass hands them over next");
    step(&mut state, Event::Listed(vec![inbox()]), at(1));
    assert!(state.heeds_due());

    assert!(!paused(offline(), 1).heeds_due());
    assert!(!State::SignedOut.heeds_due());
}

#[test]
fn requests_due_while_listing_go_before_the_first_scope() {
    let mut state = State::new(at(0));
    step(&mut state, Event::Tick, at(0));
    step(&mut state, Event::Due, at(0));
    assert_eq!(step(&mut state, Event::Listed(vec![inbox()]), at(1)), Effect::Perform);
    assert_eq!(step(&mut state, Event::Performed, at(2)), Effect::Sync(inbox()));
}

#[test]
fn a_full_pass_asked_for_while_one_reads_starts_once_it_ends() {
    let mut state = reading_inbox();
    assert_eq!(step(&mut state, Event::Refresh, at(2)), Effect::None);
    assert_eq!(step(&mut state, Event::Synced { more: false }, at(3)), Effect::Sync(archive()));
    assert_eq!(step(&mut state, Event::Synced { more: false }, at(4)), Effect::List { hurry: true });

    // This one has yet to list the mailboxes: it makes the pass asked for.
    assert_eq!(step(&mut state, Event::Reconnect, at(5)), Effect::None);
    assert_eq!(step(&mut state, Event::Listed(vec![inbox()]), at(6)), Effect::Sync(inbox()));
    assert_eq!(step(&mut state, Event::Synced { more: false }, at(7)), Effect::Changed);
}

#[test]
fn a_full_pass_due_while_requests_are_handed_over_follows_them() {
    let mut state = reading_inbox();
    finish(&mut state, at(10));
    step(&mut state, Event::Due, at(300));
    assert_eq!(step(&mut state, Event::Tick, at(310)), Effect::None);
    assert_eq!(state.next_tick(), None, "it starts once the requests are answered");
    assert_eq!(step(&mut state, Event::Performed, at(311)), Effect::List { hurry: true });

    // Due by the time the requests are answered, without a tick.
    let mut state = reading_inbox();
    finish(&mut state, at(10));
    step(&mut state, Event::Due, at(300));
    assert_eq!(step(&mut state, Event::Performed, at(320)), Effect::List { hurry: true });

    // Asked for by the person.
    let mut state = reading_inbox();
    finish(&mut state, at(10));
    step(&mut state, Event::Due, at(20));
    step(&mut state, Event::Refresh, at(21));
    assert_eq!(step(&mut state, Event::Performed, at(22)), Effect::List { hurry: true });
}

#[test]
fn a_scope_the_server_says_changed_between_passes_is_read_in_a_pass_of_its_own_that_rests_as_before() {
    let mut state = reading_inbox();
    finish(&mut state, at(10));
    let resting = state.clone();

    assert_eq!(step(&mut state, Event::Pushed(inbox()), at(20)), Effect::Sync(inbox()));
    assert!(matches!(&state, State::Working(pass) if !pass.is_full()));
    assert_eq!(state.status(), Status::Updated(Some(at(10))), "not shown checking for each push");
    assert_eq!(state.next_tick(), Some(at(10) + FULL_PASS_EVERY), "the full pass stays due when it was");
    assert_eq!(step(&mut state, Event::Synced { more: true }, at(21)), Effect::Sync(inbox()));
    assert_eq!(step(&mut state, Event::Synced { more: false }, at(22)), Effect::Changed);
    assert_eq!(state, resting);
}

#[test]
fn a_scope_pushed_during_a_pass_is_read_once_more_after_its_planned_jobs() {
    let mut state = reading_inbox();
    assert_eq!(step(&mut state, Event::Pushed(inbox()), at(2)), Effect::None);
    assert_eq!(step(&mut state, Event::Pushed(inbox()), at(2)), Effect::None, "planned once");
    assert_eq!(step(&mut state, Event::Synced { more: false }, at(3)), Effect::Sync(archive()));
    assert_eq!(step(&mut state, Event::Synced { more: false }, at(4)), Effect::Sync(inbox()));
    assert_eq!(step(&mut state, Event::Synced { more: false }, at(5)), Effect::Changed);

    // In a pass handing over requests, the scope goes after them.
    assert_eq!(step(&mut state, Event::Due, at(6)), Effect::Perform);
    assert_eq!(step(&mut state, Event::Pushed(archive()), at(7)), Effect::None);
    assert_eq!(step(&mut state, Event::Performed, at(8)), Effect::Sync(archive()));
    assert_eq!(step(&mut state, Event::Synced { more: false }, at(9)), Effect::Changed);
    assert!(matches!(state, State::Resting { last: Last::Synced { at: ended, .. }, .. } if ended == at(5)));
}

#[test]
fn a_scope_pushed_before_the_listing_or_while_planned_is_read_once() {
    let mut state = State::new(at(0));
    step(&mut state, Event::Tick, at(0));
    assert_eq!(step(&mut state, Event::Pushed(archive()), at(0)), Effect::None, "the listing plans every scope");
    assert_eq!(step(&mut state, Event::Listed(vec![inbox(), archive()]), at(1)), Effect::Sync(inbox()));
    assert_eq!(step(&mut state, Event::Pushed(archive()), at(2)), Effect::None, "it is to be read already");
    finish(&mut state, at(3));
    assert!(matches!(state, State::Resting { .. }));
}

#[test]
fn a_pushed_scope_that_cant_be_read_leaves_the_account_resting_or_paused_as_any_job_does() {
    let mut state = reading_inbox();
    finish(&mut state, at(10));
    let resting = state.clone();
    step(&mut state, Event::Pushed(inbox()), at(20));
    assert_eq!(step(&mut state, Event::Failed(refused()), at(21)), Effect::Changed);
    assert_eq!(state, resting, "the next full pass tells of it");

    step(&mut state, Event::Pushed(inbox()), at(30));
    assert_eq!(step(&mut state, Event::Failed(offline()), at(31)), Effect::Changed);
    assert_eq!(state, State::Paused { until: at(61), error: offline(), failures: 1 });
}

#[test]
fn nothing_is_read_on_a_push_while_paused_or_signed_out() {
    for mut state in [paused(offline(), 1), State::SignedOut] {
        let before = state.clone();
        assert_eq!(step(&mut state, Event::Pushed(inbox()), at(1)), Effect::None);
        assert_eq!(state, before);
    }
}

#[test]
fn older_mail_asked_for_between_passes_is_read_back_a_batch_in_a_pass_of_its_own() {
    let mut state = reading_inbox();
    finish(&mut state, at(10));
    let resting = state.clone();

    assert_eq!(step(&mut state, Event::Older(inbox()), at(20)), Effect::Older(inbox()));
    assert!(state.loads_older(&inbox()) && !state.loads_older(&archive()));
    assert_eq!(state.status(), Status::Updated(Some(at(10))), "not shown checking");
    assert_eq!(step(&mut state, Event::Synced { more: true }, at(21)), Effect::Changed, "a batch at a time");
    assert!(!state.loads_older(&inbox()));
    assert_eq!(state, resting);
}

#[test]
fn older_mail_asked_for_during_a_pass_is_read_back_once_before_the_other_scopes() {
    let mut state = reading_inbox();
    assert_eq!(step(&mut state, Event::Older(archive()), at(2)), Effect::None);
    assert_eq!(step(&mut state, Event::Older(archive()), at(2)), Effect::None, "planned once");
    assert!(state.loads_older(&archive()));
    assert_eq!(step(&mut state, Event::Synced { more: true }, at(3)), Effect::Sync(inbox()), "the scope read first");
    assert_eq!(step(&mut state, Event::Synced { more: false }, at(4)), Effect::Older(archive()));
    assert_eq!(step(&mut state, Event::Older(archive()), at(4)), Effect::None, "being read back already");
    assert_eq!(step(&mut state, Event::Synced { more: false }, at(5)), Effect::Sync(archive()));
    assert!(!state.loads_older(&archive()));
    assert_eq!(step(&mut state, Event::Synced { more: false }, at(6)), Effect::Changed);

    // Asked for before the listing, it goes before every scope.
    let mut state = State::new(at(0));
    step(&mut state, Event::Tick, at(0));
    assert_eq!(step(&mut state, Event::Older(archive()), at(0)), Effect::None);
    assert_eq!(step(&mut state, Event::Listed(vec![inbox(), archive()]), at(1)), Effect::Older(archive()));
    assert_eq!(step(&mut state, Event::Synced { more: false }, at(2)), Effect::Sync(inbox()));
}

#[test]
fn older_mail_that_cant_be_read_leaves_the_pass_and_the_accounts_state_as_they_were() {
    let mut state = reading_inbox();
    finish(&mut state, at(10));
    let resting = state.clone();
    step(&mut state, Event::Older(inbox()), at(20));
    assert_eq!(step(&mut state, Event::Failed(refused()), at(21)), Effect::Changed);
    assert_eq!(state, resting, "the person hears of it from what asked");

    let mut state = reading_inbox();
    step(&mut state, Event::Older(archive()), at(2));
    assert_eq!(step(&mut state, Event::Synced { more: false }, at(3)), Effect::Older(archive()));
    assert_eq!(step(&mut state, Event::Unlisted, at(4)), Effect::List { hurry: false });
    assert!(state.loads_older(&archive()), "until listed again");
    assert_eq!(step(&mut state, Event::Listed(vec![inbox(), archive()]), at(5)), Effect::Older(archive()));
    assert_eq!(step(&mut state, Event::Unlisted, at(6)), Effect::Sync(archive()));
    assert_eq!(step(&mut state, Event::Synced { more: false }, at(7)), Effect::Changed);
    assert_eq!(state.status(), Status::Updated(Some(at(7))), "no scope skipped");

    // A failure that stops everything drops it with the rest of the pass.
    let mut state = reading_inbox();
    step(&mut state, Event::Older(archive()), at(2));
    assert_eq!(step(&mut state, Event::Failed(offline()), at(3)), Effect::Changed);
    assert!(!state.loads_older(&archive()));
}

#[test]
fn nothing_is_read_back_while_paused_or_signed_out() {
    for mut state in [paused(offline(), 1), State::SignedOut] {
        let before = state.clone();
        assert_eq!(step(&mut state, Event::Older(inbox()), at(1)), Effect::None);
        assert_eq!(state, before);
        assert!(!state.loads_older(&inbox()));
    }
}

#[test]
fn a_change_set_naming_an_unlisted_mailbox_lists_them_again_once_before_reading_on() {
    let mut state = reading_inbox();
    assert_eq!(step(&mut state, Event::Unlisted, at(2)), Effect::List { hurry: false });
    assert_eq!(step(&mut state, Event::Listed(vec![inbox(), archive()]), at(3)), Effect::Sync(inbox()));
    assert_eq!(step(&mut state, Event::Synced { more: true }, at(4)), Effect::Sync(inbox()));

    // Listed again already: the scope can't be read this pass.
    assert_eq!(step(&mut state, Event::Unlisted, at(5)), Effect::Sync(archive()));
    assert_eq!(step(&mut state, Event::Synced { more: false }, at(6)), Effect::Changed);
    let State::Resting { last: Last::Synced { skipped, .. }, .. } = &state else { panic!("{state:?}") };
    assert_eq!(skipped.len(), 1);
    assert_eq!(skipped[0].0, inbox());
    assert!(matches!(skipped[0].1, ServerError::Garbled(_)));
}

#[test]
fn a_scope_that_fails_for_itself_is_skipped_and_the_pass_goes_on() {
    let mut state = reading_inbox();
    assert_eq!(step(&mut state, Event::Failed(refused()), at(2)), Effect::Sync(archive()));
    assert_eq!(step(&mut state, Event::Synced { more: false }, at(3)), Effect::Changed);
    assert_eq!(
        state,
        State::Resting {
            next: at(3) + FULL_PASS_EVERY,
            last: Last::Synced { at: at(3), skipped: vec![(inbox(), refused())] }
        }
    );

    // Listing again for a scope and failing to.
    let mut state = reading_inbox();
    step(&mut state, Event::Unlisted, at(2));
    assert_eq!(step(&mut state, Event::Failed(refused()), at(3)), Effect::Sync(archive()));
}

#[test]
fn mailboxes_that_cant_be_listed_fail_the_pass_until_the_next() {
    let mut state = State::new(at(0));
    step(&mut state, Event::Tick, at(0));
    assert_eq!(step(&mut state, Event::Failed(refused()), at(1)), Effect::Changed);
    assert_eq!(state, State::Resting { next: at(1) + FULL_PASS_EVERY, last: Last::Failed(refused()) });
}

#[test]
fn a_failure_that_stops_everything_pauses_longer_each_time_in_a_row() {
    let mut state = reading_inbox();
    assert_eq!(step(&mut state, Event::Failed(offline()), at(2)), Effect::Changed);
    assert_eq!(state, State::Paused { until: at(32), error: offline(), failures: 1 });
    assert_eq!(state.next_tick(), Some(at(32)));

    assert_eq!(step(&mut state, Event::Tick, at(31)), Effect::None, "not over yet");
    assert_eq!(step(&mut state, Event::Due, at(31)), Effect::None, "nothing is asked while paused");
    assert_eq!(step(&mut state, Event::Tick, at(32)), Effect::List { hurry: true });
    step(&mut state, Event::Failed(offline()), at(33));
    assert_eq!(state, State::Paused { until: at(93), error: offline(), failures: 2 });

    // The server answers: the next failure starts again from the first wait.
    step(&mut state, Event::Tick, at(93));
    step(&mut state, Event::Listed(vec![inbox()]), at(94));
    step(&mut state, Event::Failed(offline()), at(95));
    assert_eq!(state, State::Paused { until: at(125), error: offline(), failures: 1 });
}

#[test]
fn another_kind_of_failure_starts_its_own_count() {
    let busy = ServerError::RateLimited("Slow down.".to_owned());
    let mut state = paused(offline(), 4);
    step(&mut state, Event::Tick, at(30));
    step(&mut state, Event::Failed(busy.clone()), at(31));
    assert_eq!(state, State::Paused { until: at(31 + 120), error: busy, failures: 1 });
}

#[test]
fn pauses_double_up_to_the_longest_for_their_kind() {
    let wait = |error: ServerError, failures| error.pause_after(failures);
    let minutes = |m| SignedDuration::from_mins(m);
    assert_eq!(wait(offline(), 1), SignedDuration::from_secs(30));
    assert_eq!(wait(offline(), 2), minutes(1));
    assert_eq!(wait(offline(), 5), minutes(8));
    assert_eq!(wait(offline(), 6), minutes(10));
    assert_eq!(wait(offline(), u32::MAX), minutes(10));

    let busy = ServerError::RateLimited(String::new());
    assert_eq!(wait(busy.clone(), 1), minutes(2));
    assert_eq!(wait(busy.clone(), 4), minutes(16));
    assert_eq!(wait(busy, 5), minutes(30));

    let rejected = ServerError::SignInRefused(String::new());
    assert_eq!(wait(rejected.clone(), 1), minutes(15));
    assert_eq!(wait(rejected.clone(), 5), SignedDuration::from_hours(4));
    assert_eq!(wait(rejected, 6), SignedDuration::from_hours(6));
}

#[test]
fn the_person_ends_any_pause_and_a_reconnect_one_for_want_of_a_connection() {
    let rejected = ServerError::SignInRefused("Wrong password.".to_owned());
    let mut state = paused(rejected.clone(), 1);
    assert_eq!(step(&mut state, Event::Reconnect, at(1)), Effect::None);
    assert_eq!(step(&mut state, Event::Refresh, at(1)), Effect::List { hurry: true });
    step(&mut state, Event::Failed(rejected.clone()), at(2));
    assert_eq!(state, State::Paused { until: at(2 + 30 * 60), error: rejected, failures: 2 }, "still in a row");

    let mut state = paused(offline(), 3);
    assert_eq!(step(&mut state, Event::Reconnect, at(1)), Effect::List { hurry: true });
}

#[test]
fn an_account_without_credentials_waits_for_the_person() {
    let mut state = reading_inbox();
    assert_eq!(step(&mut state, Event::Failed(ServerError::NoCredentials), at(2)), Effect::Changed);
    assert_eq!(state, State::SignedOut);
    assert_eq!(state.next_tick(), None);
    for event in [Event::Tick, Event::Due, Event::Reconnect] {
        assert_eq!(step(&mut state, event, at(1000)), Effect::None);
    }
    assert_eq!(step(&mut state, Event::Refresh, at(1001)), Effect::List { hurry: true });
}

#[test]
fn requests_that_stop_everything_pause_too() {
    let mut state = reading_inbox();
    finish(&mut state, at(10));
    step(&mut state, Event::Due, at(20));
    assert_eq!(step(&mut state, Event::Failed(offline()), at(21)), Effect::Changed);
    assert_eq!(state, State::Paused { until: at(51), error: offline(), failures: 1 });
}

#[test]
fn results_that_arent_the_jobs_own_change_nothing() {
    let mut state = reading_inbox();
    let before = state.clone();
    for result in [Event::Listed(vec![archive()]), Event::Performed] {
        assert_eq!(step(&mut state, result, at(2)), Effect::None);
    }
    assert_eq!(state, before);

    let mut state = State::new(at(0));
    for result in [Event::Performed, Event::Synced { more: false }, Event::Unlisted, Event::Failed(offline())] {
        assert_eq!(step(&mut state, result, at(0)), Effect::None);
    }
    assert_eq!(state, State::new(at(0)));
}

#[test]
fn server_errors_tell_the_person_why() {
    assert_eq!(offline().to_string(), "No connection.");
    assert_eq!(ServerError::NoCredentials.to_string(), "Ore isn’t signed in to this account.");
    assert!(offline().stops_all() && ServerError::NoCredentials.stops_all());
    assert!(!refused().stops_all() && !ServerError::Garbled(String::new()).stops_all());
}

#[test]
fn only_credentials_turned_down_or_missing_want_the_person_to_sign_in() {
    assert!(ServerError::SignInRefused("Wrong password.".to_owned()).wants_sign_in());
    assert!(ServerError::NoCredentials.wants_sign_in());
    let others = [offline(), refused(), ServerError::RateLimited(String::new()), ServerError::Garbled(String::new())];
    assert!(others.iter().all(|error| !error.wants_sign_in()));
}

#[test]
fn the_person_is_shown_where_each_account_stands() {
    let mut state = State::new(at(0));
    assert_eq!(state.status(), Status::Updated(None), "not yet checked since Ore opened");
    step(&mut state, Event::Tick, at(0));
    assert_eq!(state.status(), Status::Checking);
    step(&mut state, Event::Listed(vec![inbox(), archive()]), at(1));
    finish(&mut state, at(10));
    assert_eq!(state.status(), Status::Updated(Some(at(10))));

    // Handing over requests between passes stands where the last pass left it.
    step(&mut state, Event::Due, at(20));
    assert_eq!(state.status(), Status::Updated(Some(at(10))));
    step(&mut state, Event::Failed(offline()), at(21));
    assert_eq!(state.status(), Status::Paused { why: offline(), until: at(51) });

    assert_eq!(State::SignedOut.status(), Status::SignedOut);
    let failed = State::Resting { next: at(400), last: Last::Failed(refused()) };
    assert_eq!(failed.status(), Status::Failed(refused()));
    let skipped =
        State::Resting { next: at(400), last: Last::Synced { at: at(9), skipped: vec![(inbox(), refused())] } };
    assert_eq!(skipped.status(), Status::Failed(refused()), "a scope it couldn't read");
}

#[test]
fn nothing_more_is_asked_of_a_server_while_the_person_must_sign_in_again() {
    let turned_away = ServerError::SignInRefused("The server turned down the password.".to_owned());
    assert_eq!(paused(turned_away.clone(), 1).waits_for_sign_in(), Some(turned_away.clone()));
    assert_eq!(State::SignedOut.waits_for_sign_in(), Some(ServerError::NoCredentials));

    assert_eq!(paused(offline(), 1).waits_for_sign_in(), None, "the way may be open again");
    assert_eq!(State::new(at(0)).waits_for_sign_in(), None);
    assert_eq!(reading_inbox().waits_for_sign_in(), None);

    // As the person is shown it, it says the same.
    let shown = |state: State| state.status().waits_for_sign_in();
    assert_eq!(shown(paused(turned_away.clone(), 1)), Some(turned_away));
    assert_eq!(shown(State::SignedOut), Some(ServerError::NoCredentials));
    assert_eq!(shown(paused(offline(), 1)), None);
    assert_eq!(Status::Failed(ServerError::NoCredentials).waits_for_sign_in(), None, "a pass ended short, not paused");
}

#[test]
fn the_last_full_pass_to_reach_the_server_holds_until_the_next_or_a_stop() {
    let mut state = reading_inbox();
    assert_eq!(State::new(at(0)).synced_at(), None, "none yet");
    assert_eq!(state.synced_at(), None, "not while a full pass reads");
    finish(&mut state, at(10));
    assert_eq!(state.synced_at(), Some(at(10)));

    step(&mut state, Event::Pushed(inbox()), at(20));
    assert_eq!(state.synced_at(), Some(at(10)), "a pass between full passes stands where the last left it");
    step(&mut state, Event::Synced { more: false }, at(21));
    assert_eq!(state.synced_at(), Some(at(10)));

    step(&mut state, Event::Refresh, at(30));
    step(&mut state, Event::Failed(refused()), at(31));
    assert_eq!(state.synced_at(), None, "mailboxes that couldn't be listed reached nothing to read");
    step(&mut state, Event::Refresh, at(40));
    step(&mut state, Event::Failed(offline()), at(41));
    assert_eq!(state.synced_at(), None, "nor while paused");
    assert_eq!(State::SignedOut.synced_at(), None);
}

#[test]
fn a_server_lost_is_in_reach_again_once_a_full_pass_gets_to_its_end() {
    let mut state = State::new(at(0));
    assert!(state.lost_server(), "not reached yet since Ore opened");
    step(&mut state, Event::Tick, at(0));
    step(&mut state, Event::Listed(vec![inbox(), archive()]), at(1));
    assert!(state.lost_server(), "it answered, and may be gone again before the pass is done");
    finish(&mut state, at(2));
    assert!(!state.lost_server());
    step(&mut state, Event::Refresh, at(3));
    assert!(!state.lost_server(), "asked for mail, not lost");

    step(&mut state, Event::Failed(offline()), at(4));
    assert!(state.lost_server(), "paused");
    step(&mut state, Event::Tick, at(34));
    assert!(state.lost_server(), "tried again, and yet to answer");
    step(&mut state, Event::Failed(refused()), at(35));
    assert!(!state.lost_server(), "it refused to list: it answered all the pass asked");

    step(&mut state, Event::Due, at(36));
    step(&mut state, Event::Reconnect, at(37));
    assert!(state.lost_server(), "the way to it may have closed for a while");
    assert_eq!(step(&mut state, Event::Performed, at(38)), Effect::List { hurry: true });
    assert!(state.lost_server(), "handing over requests reads nothing to its end");
    step(&mut state, Event::Listed(vec![]), at(39));
    assert!(!state.lost_server());

    step(&mut state, Event::Reconnect, at(40));
    step(&mut state, Event::Failed(ServerError::NoCredentials), at(41));
    assert!(state.lost_server(), "signed out");
}

#[test]
fn a_reconnect_while_a_pause_is_being_ended_keeps_the_count_of_its_failures() {
    let mut state = paused(offline(), 2);
    step(&mut state, Event::Refresh, at(5));
    step(&mut state, Event::Reconnect, at(6));
    step(&mut state, Event::Failed(offline()), at(7));
    assert!(matches!(state, State::Paused { failures: 3, .. }), "{state:?}");
}
