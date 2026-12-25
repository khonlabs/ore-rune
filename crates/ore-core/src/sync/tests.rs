use jiff::{SignedDuration, Timestamp};

use super::mail::{Answer, Ask, Event, Fetch, MailTask, State};
use super::{FULL_PASS_EVERY, Last, Order, READ_AGAIN_AFTER, ServerError, Status, step};
use crate::{RemoteMailboxId, Rest, SyncScope};

type Effect = super::Effect<MailTask>;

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

fn pushed(scope: SyncScope) -> Event {
    Event::Asked(Ask::Pushed(scope))
}

fn older(scope: SyncScope) -> Event {
    Event::Asked(Ask::Older(scope))
}

/// A change set applied, leaving `rest` to say.
fn synced(rest: Rest) -> Event {
    Event::Did(Answer::Synced { rest })
}

const UNLISTED: Event = Event::Did(Answer::Unlisted);

/// Reading `scope` on.
fn sync(scope: SyncScope) -> Effect {
    Effect::Do(Fetch::Sync(scope))
}

/// Reading `scope` back.
fn read_back(scope: SyncScope) -> Effect {
    Effect::Do(Fetch::Older(scope))
}

/// An account whose full pass, started at 0, has listed INBOX and Archive and is reading INBOX.
fn reading_inbox() -> State {
    let mut state = State::new(at(0));
    assert_eq!(step(&mut state, Event::Tick, at(0)), Effect::List { hurry: true });
    assert_eq!(step(&mut state, Event::Listed(vec![inbox(), archive()]), at(1)), sync(inbox()));
    state
}

/// The rest of a full pass, from reading INBOX: what each scope's last change set asks, then
/// the pass ending at `end`.
fn finish(state: &mut State, end: Timestamp) {
    assert_eq!(step(state, synced(Rest::Nothing), end), sync(archive()));
    assert_eq!(step(state, synced(Rest::Nothing), end), Effect::Changed);
}

/// An account paused from 0 to 30.
fn paused(error: ServerError, failures: u32) -> State {
    paused_from(0, 30, error, failures)
}

/// An account paused from `since` to `until` by a failure met reading.
fn paused_from(since: i64, until: i64, error: ServerError, failures: u32) -> State {
    State::Paused {
        since: at(since),
        until: at(until),
        error,
        failures,
        order: Order::HandOverFirst,
        failing: Vec::new(),
    }
}

#[test]
fn a_full_pass_lists_the_mailboxes_then_reads_each_scope_in_turn_and_rests() {
    let mut state = reading_inbox();
    assert_eq!(step(&mut state, synced(Rest::New), at(2)), sync(inbox()));
    assert_eq!(step(&mut state, synced(Rest::Nothing), at(3)), sync(archive()));
    assert_eq!(step(&mut state, synced(Rest::Nothing), at(4)), Effect::Changed);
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
    assert!(matches!(&state, State::Working { pass, .. } if !pass.is_full()));
    assert_eq!(state.next_tick(), Some(at(10) + FULL_PASS_EVERY), "the full pass stays due when it was");
    assert_eq!(step(&mut state, Event::Performed, at(21)), Effect::Changed);
    assert_eq!(state, resting);
}

#[test]
fn requests_that_come_due_in_a_full_pass_go_before_its_next_job() {
    let mut state = reading_inbox();
    assert_eq!(step(&mut state, Event::Due, at(2)), Effect::None);
    assert_eq!(step(&mut state, synced(Rest::New), at(3)), Effect::Perform);
    assert_eq!(step(&mut state, Event::Performed, at(4)), sync(inbox()), "INBOX had more to read");
    assert_eq!(step(&mut state, Event::Due, at(5)), Effect::None);
    assert_eq!(step(&mut state, synced(Rest::Nothing), at(6)), Effect::Perform);
    assert_eq!(step(&mut state, Event::Performed, at(7)), sync(archive()));

    assert_eq!(step(&mut state, Event::Due, at(8)), Effect::None);
    assert_eq!(step(&mut state, synced(Rest::Nothing), at(9)), Effect::Perform, "the last job too");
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
    assert_eq!(step(&mut state, Event::Performed, at(2)), sync(inbox()));
}

#[test]
fn a_full_pass_asked_for_while_one_reads_starts_once_it_ends() {
    let mut state = reading_inbox();
    assert_eq!(step(&mut state, Event::Refresh, at(2)), Effect::None);
    assert_eq!(step(&mut state, synced(Rest::Nothing), at(3)), sync(archive()));
    assert_eq!(step(&mut state, synced(Rest::Nothing), at(4)), Effect::List { hurry: true });

    // This one has yet to list the mailboxes: it makes the pass asked for.
    assert_eq!(step(&mut state, Event::Reconnect, at(5)), Effect::None);
    assert_eq!(step(&mut state, Event::Listed(vec![inbox()]), at(6)), sync(inbox()));
    assert_eq!(step(&mut state, synced(Rest::Nothing), at(7)), Effect::Changed);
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

    assert_eq!(step(&mut state, pushed(inbox()), at(20)), sync(inbox()));
    assert!(matches!(&state, State::Working { pass, .. } if !pass.is_full()));
    assert_eq!(state.status(), Status::Updated(Some(at(10))), "not shown checking for each push");
    assert_eq!(state.next_tick(), Some(at(10) + FULL_PASS_EVERY), "the full pass stays due when it was");
    assert_eq!(step(&mut state, synced(Rest::New), at(21)), sync(inbox()));
    assert_eq!(step(&mut state, synced(Rest::Nothing), at(22)), Effect::Changed);
    assert_eq!(state, resting);
}

#[test]
fn a_scope_pushed_during_a_pass_is_read_once_more_after_its_planned_jobs() {
    let mut state = reading_inbox();
    assert_eq!(step(&mut state, pushed(inbox()), at(2)), Effect::None);
    assert_eq!(step(&mut state, pushed(inbox()), at(2)), Effect::None, "planned once");
    assert_eq!(step(&mut state, synced(Rest::Nothing), at(3)), sync(archive()));
    assert_eq!(step(&mut state, synced(Rest::Nothing), at(4)), sync(inbox()));
    assert_eq!(step(&mut state, synced(Rest::Nothing), at(5)), Effect::Changed);

    // In a pass handing over requests, the scope goes after them.
    assert_eq!(step(&mut state, Event::Due, at(6)), Effect::Perform);
    assert_eq!(step(&mut state, pushed(archive()), at(7)), Effect::None);
    assert_eq!(step(&mut state, Event::Performed, at(8)), sync(archive()));
    assert_eq!(step(&mut state, synced(Rest::Nothing), at(9)), Effect::Changed);
    assert!(matches!(state, State::Resting { last: Last::Synced { at: ended, .. }, .. } if ended == at(5)));
}

#[test]
fn a_scope_pushed_before_the_listing_or_while_planned_is_read_once() {
    let mut state = State::new(at(0));
    step(&mut state, Event::Tick, at(0));
    assert_eq!(step(&mut state, pushed(archive()), at(0)), Effect::None, "the listing plans every scope");
    assert_eq!(step(&mut state, Event::Listed(vec![inbox(), archive()]), at(1)), sync(inbox()));
    assert_eq!(step(&mut state, pushed(archive()), at(2)), Effect::None, "it is to be read already");
    finish(&mut state, at(3));
    assert!(matches!(state, State::Resting { .. }));
}

#[test]
fn an_account_whose_worker_stopped_reads_first_and_hands_over_last() {
    let mut state = State::restarted(offline(), at(0));
    assert_eq!(step(&mut state, Event::Refresh, at(0)), Effect::List { hurry: true }, "what waits is due with it");
    step(&mut state, Event::Due, at(1));
    assert_eq!(step(&mut state, Event::Listed(vec![inbox()]), at(1)), sync(inbox()));
    assert_eq!(step(&mut state, synced(Rest::Nothing), at(2)), Effect::Perform);
    assert_eq!(step(&mut state, Event::Performed, at(3)), Effect::Changed);
    step(&mut state, Event::Refresh, at(4));
    step(&mut state, Event::Due, at(4));
    assert_eq!(step(&mut state, Event::Listed(vec![inbox()]), at(5)), Effect::Perform, "handed over first again");
}

#[test]
fn a_pushed_scope_that_cant_be_read_is_told_and_read_again_soon_with_the_rest() {
    let mut state = reading_inbox();
    finish(&mut state, at(10));
    step(&mut state, pushed(inbox()), at(20));
    assert_eq!(step(&mut state, Event::Failed(refused()), at(21)), Effect::Changed);
    assert_eq!(state.status(), Status::Failed(refused()), "what the server told of isn’t here");
    assert_eq!(state.synced_at(), Some(at(10)), "the last full pass reached the server as before");
    assert_eq!(state.next_tick(), Some(at(51)), "the server may never tell of it again");
    assert_eq!(step(&mut state, Event::Tick, at(51)), Effect::List { hurry: true });

    // A full pass that can't read it either: no reason to hurry the next, whatever the server tells.
    step(&mut state, Event::Listed(vec![inbox(), archive()]), at(52));
    step(&mut state, Event::Failed(refused()), at(53));
    step(&mut state, synced(Rest::Nothing), at(54));
    assert_eq!(state.next_tick(), Some(at(54) + FULL_PASS_EVERY));
    step(&mut state, pushed(inbox()), at(60));
    step(&mut state, Event::Failed(refused()), at(61));
    assert_eq!(state.next_tick(), Some(at(54) + FULL_PASS_EVERY));
    assert_eq!(state.status(), Status::Failed(refused()));

    // Read at last, it is in step again.
    step(&mut state, pushed(inbox()), at(70));
    step(&mut state, synced(Rest::Nothing), at(71));
    assert_eq!(state.status(), Status::Updated(Some(at(54))));
}

#[test]
fn a_pushed_scope_met_by_a_failure_that_stops_everything_pauses_as_any_job_does() {
    let mut state = reading_inbox();
    finish(&mut state, at(10));
    step(&mut state, pushed(inbox()), at(30));
    assert_eq!(step(&mut state, Event::Failed(offline()), at(31)), Effect::Changed);
    assert!(matches!(state, State::Paused { until, failures: 1, .. } if until == at(61)), "{state:?}");
}

#[test]
fn nothing_is_read_on_a_push_while_paused_or_signed_out() {
    for mut state in [paused(offline(), 1), State::SignedOut] {
        let before = state.clone();
        assert_eq!(step(&mut state, pushed(inbox()), at(1)), Effect::None);
        assert_eq!(state, before);
    }
}

#[test]
fn older_mail_asked_for_between_passes_is_read_back_a_batch_in_a_pass_of_its_own() {
    let mut state = reading_inbox();
    finish(&mut state, at(10));
    let resting = state.clone();

    assert_eq!(step(&mut state, older(inbox()), at(20)), read_back(inbox()));
    assert!(state.loads_older(&inbox()) && !state.loads_older(&archive()));
    assert_eq!(state.status(), Status::Updated(Some(at(10))), "not shown checking");
    assert_eq!(step(&mut state, synced(Rest::New), at(21)), Effect::Changed, "a batch at a time");
    assert!(!state.loads_older(&inbox()));
    assert_eq!(state, resting);
}

#[test]
fn older_mail_asked_for_during_a_pass_is_read_back_once_before_the_other_scopes() {
    let mut state = reading_inbox();
    assert_eq!(step(&mut state, older(archive()), at(2)), Effect::None);
    assert_eq!(step(&mut state, older(archive()), at(2)), Effect::None, "planned once");
    assert!(state.loads_older(&archive()));
    assert_eq!(step(&mut state, synced(Rest::New), at(3)), read_back(archive()), "before the rest");
    assert_eq!(step(&mut state, older(archive()), at(4)), Effect::None, "being read back already");
    assert_eq!(step(&mut state, synced(Rest::New), at(4)), sync(inbox()), "a batch, then on");
    assert_eq!(step(&mut state, synced(Rest::Nothing), at(5)), sync(archive()));
    assert!(!state.loads_older(&archive()));
    assert_eq!(step(&mut state, synced(Rest::Nothing), at(6)), Effect::Changed);

    // Asked for before the listing, it goes before every scope.
    let mut state = State::new(at(0));
    step(&mut state, Event::Tick, at(0));
    assert_eq!(step(&mut state, older(archive()), at(0)), Effect::None);
    assert_eq!(step(&mut state, Event::Listed(vec![inbox(), archive()]), at(1)), read_back(archive()));
    assert_eq!(step(&mut state, synced(Rest::Nothing), at(2)), sync(inbox()));
}

#[test]
fn a_scope_with_only_old_mail_left_to_say_lets_the_others_give_their_new_mail_first() {
    let mut state = reading_inbox();
    assert_eq!(step(&mut state, Event::Due, at(2)), Effect::None);
    assert_eq!(step(&mut state, synced(Rest::Old), at(3)), Effect::Perform);
    assert_eq!(step(&mut state, Event::Performed, at(4)), sync(archive()));
    assert_eq!(step(&mut state, synced(Rest::Old), at(5)), sync(inbox()), "by turns");
    assert_eq!(step(&mut state, synced(Rest::Old), at(6)), sync(archive()));

    // The server says that something came: that goes before the rest of the others.
    assert_eq!(step(&mut state, pushed(archive()), at(7)), Effect::None);
    let receipts = SyncScope::Mailbox(RemoteMailboxId::new("Receipts"));
    assert_eq!(step(&mut state, pushed(receipts.clone()), at(7)), Effect::None);
    assert_eq!(step(&mut state, synced(Rest::Old), at(8)), sync(archive()), "read once");
    assert_eq!(step(&mut state, synced(Rest::Nothing), at(9)), sync(receipts));
    assert_eq!(step(&mut state, synced(Rest::Nothing), at(10)), sync(inbox()));
    assert_eq!(step(&mut state, synced(Rest::Nothing), at(11)), Effect::Changed);
    assert_eq!(state.status(), Status::Updated(Some(at(11))));
}

/// Weeks of old mail take many reads, and what is to be handed over last doesn't wait for them.
#[test]
fn what_is_handed_over_last_goes_once_each_scope_has_given_its_new_mail() {
    let mut state = reading_inbox();
    finish(&mut state, at(10));
    step(&mut state, Event::Due, at(20));
    step(&mut state, Event::Failed(offline()), at(21));
    step(&mut state, Event::Tick, at(51));
    step(&mut state, Event::Due, at(51));
    assert_eq!(step(&mut state, Event::Listed(vec![inbox(), archive()]), at(52)), sync(inbox()));
    assert_eq!(step(&mut state, synced(Rest::Old), at(53)), sync(archive()), "it is unread");
    assert_eq!(step(&mut state, synced(Rest::Old), at(54)), Effect::Perform);
    assert_eq!(step(&mut state, Event::Performed, at(55)), sync(inbox()));
}

#[test]
fn older_mail_asked_for_while_the_mailboxes_cant_be_listed_is_read_back_in_a_pass_of_its_own() {
    let mut state = State::new(at(0));
    step(&mut state, Event::Tick, at(0));
    assert_eq!(step(&mut state, older(inbox()), at(1)), Effect::None);
    assert_eq!(step(&mut state, Event::Failed(refused()), at(2)), read_back(inbox()), "none the worse for the listing");
    assert_eq!(step(&mut state, synced(Rest::Nothing), at(3)), Effect::Changed);
    let last = Last::Failed { at: at(2), why: refused() };
    assert_eq!(state, State::Resting { next: at(2) + FULL_PASS_EVERY, last });
}

#[test]
fn older_mail_that_cant_be_read_leaves_the_pass_and_the_accounts_state_as_they_were() {
    let mut state = reading_inbox();
    finish(&mut state, at(10));
    let resting = state.clone();
    step(&mut state, older(inbox()), at(20));
    assert_eq!(step(&mut state, Event::Failed(refused()), at(21)), Effect::Changed);
    assert_eq!(state, resting, "the person hears of it from what asked");

    let mut state = reading_inbox();
    step(&mut state, older(archive()), at(2));
    assert_eq!(step(&mut state, synced(Rest::Nothing), at(3)), read_back(archive()));
    assert_eq!(step(&mut state, UNLISTED, at(4)), Effect::List { hurry: false });
    assert!(state.loads_older(&archive()), "until listed again");
    assert_eq!(step(&mut state, Event::Listed(vec![inbox(), archive()]), at(5)), read_back(archive()));
    assert_eq!(step(&mut state, UNLISTED, at(6)), sync(archive()));
    assert_eq!(step(&mut state, synced(Rest::Nothing), at(7)), Effect::Changed);
    assert_eq!(state.status(), Status::Updated(Some(at(7))), "no scope skipped");

    // A failure that stops everything drops it with the rest of the pass.
    let mut state = reading_inbox();
    step(&mut state, older(archive()), at(2));
    assert_eq!(step(&mut state, Event::Failed(offline()), at(3)), Effect::Changed);
    assert!(!state.loads_older(&archive()));
}

#[test]
fn nothing_is_read_back_while_paused_or_signed_out() {
    for mut state in [paused(offline(), 1), State::SignedOut] {
        let before = state.clone();
        assert_eq!(step(&mut state, older(inbox()), at(1)), Effect::None);
        assert_eq!(state, before);
        assert!(!state.loads_older(&inbox()));
    }
}

#[test]
fn a_change_set_naming_an_unlisted_mailbox_lists_them_again_once_before_reading_on() {
    let mut state = reading_inbox();
    assert_eq!(step(&mut state, UNLISTED, at(2)), Effect::List { hurry: false });
    assert_eq!(step(&mut state, Event::Listed(vec![inbox(), archive()]), at(3)), sync(inbox()));
    assert_eq!(step(&mut state, synced(Rest::New), at(4)), sync(inbox()));

    // Listed again already: the scope can't be read this pass.
    assert_eq!(step(&mut state, UNLISTED, at(5)), sync(archive()));
    assert_eq!(step(&mut state, synced(Rest::Nothing), at(6)), Effect::Changed);
    let State::Resting { last: Last::Synced { skipped, .. }, .. } = &state else { panic!("{state:?}") };
    assert_eq!(skipped.len(), 1);
    assert_eq!(skipped[0].0, inbox());
    assert!(matches!(skipped[0].1, ServerError::Garbled(_)));
}

#[test]
fn a_scope_that_fails_for_itself_is_skipped_and_the_pass_goes_on() {
    // Whether or not some of it was read first.
    for failed in [Event::Failed(refused()), synced(Rest::Refused(refused()))] {
        let mut state = reading_inbox();
        assert_eq!(step(&mut state, failed, at(2)), sync(archive()));
        assert_eq!(step(&mut state, synced(Rest::Nothing), at(3)), Effect::Changed);
        assert_eq!(
            state,
            State::Resting {
                next: at(3) + FULL_PASS_EVERY,
                last: Last::Synced { at: at(3), skipped: vec![(inbox(), refused())] }
            }
        );
    }

    // Listing again for a scope and failing to.
    let mut state = reading_inbox();
    step(&mut state, UNLISTED, at(2));
    assert_eq!(step(&mut state, Event::Failed(refused()), at(3)), sync(archive()));
}

#[test]
fn mailboxes_that_cant_be_listed_fail_the_pass_until_the_next() {
    let mut state = State::new(at(0));
    step(&mut state, Event::Tick, at(0));
    assert_eq!(step(&mut state, Event::Failed(refused()), at(1)), Effect::Changed);
    assert_eq!(
        state,
        State::Resting { next: at(1) + FULL_PASS_EVERY, last: Last::Failed { at: at(1), why: refused() } }
    );
}

#[test]
fn a_failure_that_stops_everything_pauses_longer_each_time_in_a_row() {
    let mut state = reading_inbox();
    let paused = |since, until, failures| {
        let (order, failing) = (Order::HandOverFirst, vec![inbox()]);
        State::Paused { since: at(since), until: at(until), error: offline(), failures, order, failing }
    };
    assert_eq!(step(&mut state, Event::Failed(offline()), at(2)), Effect::Changed);
    assert_eq!(state, paused(2, 32, 1));
    assert_eq!(state.next_tick(), Some(at(32)));

    assert_eq!(step(&mut state, Event::Tick, at(31)), Effect::None, "not over yet");
    assert_eq!(step(&mut state, Event::Due, at(31)), Effect::None, "nothing is asked while paused");
    assert_eq!(step(&mut state, Event::Tick, at(32)), Effect::List { hurry: true });
    step(&mut state, Event::Failed(offline()), at(33));
    assert_eq!(state, paused(33, 93, 2));

    // The server answers: the next failure starts again from the first wait.
    step(&mut state, Event::Tick, at(93));
    step(&mut state, Event::Listed(vec![inbox()]), at(94));
    step(&mut state, synced(Rest::New), at(95));
    step(&mut state, Event::Failed(offline()), at(95));
    assert_eq!(state, paused(95, 125, 1));
}

#[test]
fn a_mailbox_the_server_drops_ore_at_each_time_keeps_no_other_from_being_read() {
    let mut state = reading_inbox();
    step(&mut state, Event::Failed(offline()), at(2));
    assert_eq!(state.status(), Status::Paused { why: offline(), until: at(32) }, "the server may be gone");

    // It lists the mailboxes, and is gone again at the same one: that one is passed over.
    step(&mut state, Event::Tick, at(32));
    assert_eq!(step(&mut state, Event::Listed(vec![inbox(), archive()]), at(33)), sync(inbox()));
    assert_eq!(step(&mut state, Event::Failed(offline()), at(34)), sync(archive()));
    assert_eq!(step(&mut state, synced(Rest::Nothing), at(35)), Effect::Changed);
    let last = Last::Synced { at: at(35), skipped: vec![(inbox(), offline())] };
    assert_eq!(state, State::Resting { next: at(35) + FULL_PASS_EVERY, last });

    // Gone at another, it may be gone again.
    step(&mut state, pushed(archive()), at(40));
    step(&mut state, Event::Failed(offline()), at(41));
    assert_eq!(state.status(), Status::Paused { why: offline(), until: at(71) });
}

#[test]
fn a_server_that_lists_the_mailboxes_and_is_gone_at_each_is_out_of_reach() {
    let mut state = reading_inbox();
    step(&mut state, Event::Failed(offline()), at(2));
    step(&mut state, Event::Tick, at(32));
    step(&mut state, Event::Listed(vec![inbox(), archive()]), at(33));
    assert_eq!(step(&mut state, Event::Failed(offline()), at(34)), sync(archive()));
    step(&mut state, Event::Failed(offline()), at(35));
    assert_eq!(state.status(), Status::Paused { why: offline(), until: at(65) });

    // Known to fail at each, it is asked for each all the same: one may be read again.
    step(&mut state, Event::Tick, at(65));
    step(&mut state, Event::Listed(vec![inbox(), archive()]), at(66));
    assert_eq!(step(&mut state, Event::Failed(offline()), at(67)), sync(archive()));
    step(&mut state, Event::Failed(offline()), at(68));
    assert_eq!(state.status(), Status::Paused { why: offline(), until: at(98) });
    assert!(state.lost_server());
}

#[test]
fn a_mailbox_read_a_part_at_a_time_over_a_way_that_breaks_is_read_on_soon_each_time() {
    let mut state = reading_inbox();
    let mut now = at(2);
    for _ in 0..3 {
        assert_eq!(step(&mut state, synced(Rest::New), now), sync(inbox()));
        step(&mut state, Event::Failed(offline()), now);
        assert_eq!(state.status(), Status::Paused { why: offline(), until: now + SignedDuration::from_secs(30) });
        now += SignedDuration::from_secs(30);
        step(&mut state, Event::Tick, now);
        assert_eq!(step(&mut state, Event::Listed(vec![inbox(), archive()]), now), sync(inbox()));
    }
}

#[test]
fn another_kind_of_failure_starts_its_own_count() {
    let busy = ServerError::RateLimited("Slow down.".to_owned());
    let mut state = paused(offline(), 4);
    step(&mut state, Event::Tick, at(30));
    step(&mut state, Event::Failed(busy.clone()), at(31));
    assert_eq!(state, paused_from(31, 31 + 120, busy, 1));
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
    assert_eq!(state, paused_from(2, 2 + 30 * 60, rejected, 2), "still in a row");

    let mut state = paused(offline(), 3);
    assert_eq!(step(&mut state, Event::Reconnect, at(10)), Effect::List { hurry: true });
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
    assert!(matches!(state, State::Paused { until, failures: 1, .. } if until == at(51)), "{state:?}");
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
    for result in [Event::Performed, synced(Rest::Nothing), UNLISTED, Event::Failed(offline())] {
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
    let failed = State::Resting { next: at(400), last: Last::Failed { at: at(9), why: refused() } };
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

    step(&mut state, pushed(inbox()), at(20));
    assert_eq!(state.synced_at(), Some(at(10)), "a pass between full passes stands where the last left it");
    step(&mut state, synced(Rest::Nothing), at(21));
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

/// How long `state`, which is to be paused, stays so from `now`.
fn pause_left(state: &State, now: Timestamp) -> SignedDuration {
    let State::Paused { until, .. } = state else { panic!("{state:?}") };
    until.duration_since(now)
}

#[test]
fn a_reconnect_counts_the_failures_in_a_row_afresh() {
    // An outage: each try before the way was open again made the next wait longer.
    let mut state = paused(offline(), 5);
    assert_eq!(step(&mut state, Event::Reconnect, at(60)), Effect::List { hurry: true });
    step(&mut state, Event::Failed(offline()), at(61));
    assert_eq!(pause_left(&state, at(61)), SignedDuration::from_secs(30), "the first wait: the way is another");

    // Coming back to Ore again and again during one no longer lengthens it.
    for turn in 1..=6 {
        step(&mut state, Event::Reconnect, at(61 + turn * 10));
        step(&mut state, Event::Failed(offline()), at(62 + turn * 10));
        assert!(pause_left(&state, at(62 + turn * 10)) <= SignedDuration::from_secs(30), "{state:?}");
    }
}

#[test]
fn a_server_that_is_down_is_tried_no_more_than_every_few_seconds_however_often_the_way_seems_open() {
    let mut state = reading_inbox();
    step(&mut state, Event::Failed(offline()), at(100));
    let mut tried = Vec::new();
    for second in 101..=120 {
        for event in [Event::Reconnect, Event::Tick] {
            if step(&mut state, event, at(second)) == (Effect::List { hurry: true }) {
                tried.push(second);
                step(&mut state, Event::Failed(offline()), at(second));
            }
        }
    }
    assert_eq!(tried, [105, 110, 115, 120]);
}

#[test]
fn a_job_the_way_may_have_closed_under_is_tried_again_soon() {
    // The listing itself was asked over the way that closed: failing, it says nothing of the new one.
    let mut state = State::new(at(0));
    step(&mut state, Event::Tick, at(0));
    assert_eq!(step(&mut state, Event::Reconnect, at(5)), Effect::None, "it makes the pass asked for");
    step(&mut state, Event::Failed(offline()), at(40));
    assert_eq!(pause_left(&state, at(40)), SignedDuration::from_secs(5));
    assert_eq!(step(&mut state, Event::Tick, at(45)), Effect::List { hurry: true });
    step(&mut state, Event::Failed(offline()), at(46));
    assert_eq!(pause_left(&state, at(46)), SignedDuration::from_secs(30), "asked over the new way, and failed");

    // So for any other job, and whatever paused the account before it.
    let mut state = paused(offline(), 4);
    step(&mut state, Event::Refresh, at(5));
    step(&mut state, Event::Listed(vec![inbox()]), at(6));
    step(&mut state, Event::Reconnect, at(7));
    step(&mut state, Event::Failed(offline()), at(50));
    assert_eq!(pause_left(&state, at(50)), SignedDuration::from_secs(5));

    // One that goes well leaves the rest of the pass as any other.
    let mut state = reading_inbox();
    step(&mut state, Event::Reconnect, at(2));
    assert_eq!(step(&mut state, synced(Rest::Nothing), at(3)), sync(archive()));
    step(&mut state, Event::Failed(offline()), at(4));
    assert_eq!(pause_left(&state, at(4)), SignedDuration::from_secs(30));

    // A server that asks Ore to slow down, or turns it away, answered: it is let be as ever.
    let mut state = reading_inbox();
    step(&mut state, Event::Reconnect, at(2));
    step(&mut state, Event::Failed(ServerError::RateLimited("Slow down.".to_owned())), at(3));
    assert_eq!(pause_left(&state, at(3)), SignedDuration::from_mins(2));
}

#[test]
fn a_pass_after_handing_over_stopped_everything_reads_first_and_hands_over_last() {
    let mut state = reading_inbox();
    finish(&mut state, at(10));
    step(&mut state, Event::Due, at(20));
    step(&mut state, Event::Failed(offline()), at(21));

    // A change the server keeps dropping: new mail comes all the same.
    for turn in 0..3 {
        let resumed = at(51 + turn * 100);
        assert_eq!(step(&mut state, Event::Tick, resumed), Effect::List { hurry: false }, "it keeps its own wait");
        assert_eq!(step(&mut state, Event::Due, resumed), Effect::None);
        assert_eq!(step(&mut state, Event::Listed(vec![inbox(), archive()]), resumed), sync(inbox()));
        assert_eq!(step(&mut state, synced(Rest::Nothing), resumed), sync(archive()));
        assert_eq!(step(&mut state, synced(Rest::Nothing), resumed), Effect::Perform);
        step(&mut state, Event::Failed(offline()), resumed);
        assert_eq!(pause_left(&state, resumed), SignedDuration::from_secs(30), "the server answered all the rest");
    }

    // The person asks: all of it is tried now, in the same order.
    assert_eq!(step(&mut state, Event::Refresh, at(400)), Effect::List { hurry: true });
    step(&mut state, Event::Due, at(400));
    assert_eq!(step(&mut state, Event::Listed(vec![inbox()]), at(401)), sync(inbox()));
    assert_eq!(step(&mut state, synced(Rest::Nothing), at(402)), Effect::Perform);
    assert_eq!(step(&mut state, Event::Performed, at(403)), Effect::Changed);

    // Handed over at last, what changes here goes first again.
    step(&mut state, Event::Refresh, at(410));
    step(&mut state, Event::Due, at(410));
    assert_eq!(step(&mut state, Event::Listed(vec![inbox()]), at(411)), Effect::Perform);
}

/// Weeks of mail take many reads: what the person does here isn't kept from the server meanwhile.
#[test]
fn a_scope_with_much_to_say_keeps_what_is_handed_over_last_waiting_for_a_read_of_it_alone() {
    let mut state = reading_inbox();
    finish(&mut state, at(10));
    step(&mut state, Event::Due, at(20));
    step(&mut state, Event::Failed(offline()), at(21));
    step(&mut state, Event::Tick, at(51));
    step(&mut state, Event::Due, at(51));
    assert_eq!(step(&mut state, Event::Listed(vec![inbox(), archive()]), at(52)), sync(inbox()));
    assert_eq!(step(&mut state, synced(Rest::New), at(53)), sync(inbox()), "Archive is unread");
    assert_eq!(step(&mut state, synced(Rest::Nothing), at(54)), sync(archive()));
    assert_eq!(step(&mut state, synced(Rest::New), at(55)), Effect::Perform);
    assert_eq!(step(&mut state, Event::Performed, at(56)), sync(archive()), "then reads on");
}

#[test]
fn a_pass_that_fails_before_it_hands_over_leaves_that_last_for_the_next() {
    let mut state = reading_inbox();
    step(&mut state, Event::Due, at(2));
    step(&mut state, synced(Rest::Nothing), at(3));
    step(&mut state, Event::Failed(offline()), at(4));
    step(&mut state, Event::Tick, at(34));
    step(&mut state, Event::Failed(offline()), at(35));
    assert_eq!(step(&mut state, Event::Tick, at(95)), Effect::List { hurry: false });
    step(&mut state, Event::Due, at(95));
    assert_eq!(step(&mut state, Event::Listed(vec![inbox()]), at(96)), sync(inbox()));
}

#[test]
fn credentials_renewed_while_a_job_with_the_old_ones_is_under_way_are_tried_at_once_when_it_is_turned_down() {
    for turned_down in [ServerError::SignInRefused("Wrong password.".to_owned()), ServerError::NoCredentials] {
        let mut state = State::new(at(0));
        step(&mut state, Event::Tick, at(0));
        assert_eq!(step(&mut state, Event::SignedIn, at(1)), Effect::None, "the job under way is waited for");
        // The network changed too: that says nothing of the credentials.
        step(&mut state, Event::Reconnect, at(1));
        assert_eq!(step(&mut state, Event::Failed(turned_down.clone()), at(2)), Effect::List { hurry: true });

        assert_eq!(step(&mut state, Event::Failed(turned_down.clone()), at(3)), Effect::Changed, "the new ones");
        assert_eq!(state.waits_for_sign_in(), Some(turned_down));
    }
}

#[test]
fn signing_in_again_ends_any_pause_and_counts_the_failures_in_a_row_afresh() {
    let turned_down = ServerError::SignInRefused("Wrong password.".to_owned());
    for error in [turned_down.clone(), offline()] {
        let mut state = paused(error, 4);
        assert_eq!(step(&mut state, Event::SignedIn, at(1)), Effect::List { hurry: true });
        step(&mut state, Event::Failed(turned_down.clone()), at(2));
        assert_eq!(pause_left(&state, at(2)), turned_down.pause_after(1));
    }
    let mut state = State::SignedOut;
    assert_eq!(step(&mut state, Event::SignedIn, at(1)), Effect::List { hurry: true });
}

#[test]
fn signing_in_again_between_passes_has_the_server_reached_afresh() {
    let mut state = reading_inbox();
    finish(&mut state, at(1));
    assert!(!state.lost_server());
    assert_eq!(step(&mut state, Event::SignedIn, at(2)), Effect::List { hurry: true });
    assert!(state.lost_server(), "mail it was turned away with waits to be tried once it answers");
}

#[test]
fn what_the_server_says_changed_while_it_lists_is_read_soon_though_the_listing_fails() {
    let mut state = State::new(at(0));
    step(&mut state, Event::Tick, at(0));
    step(&mut state, pushed(inbox()), at(1));
    step(&mut state, Event::Failed(refused()), at(2));
    assert_eq!(state.status(), Status::Failed(refused()));
    assert_eq!(state.next_tick(), Some(at(2) + READ_AGAIN_AFTER), "it may never say so again");

    // With nothing heard, the next comes as ever.
    assert_eq!(step(&mut state, Event::Tick, at(32)), Effect::List { hurry: true });
    step(&mut state, Event::Failed(refused()), at(33));
    assert_eq!(state.next_tick(), Some(at(33) + FULL_PASS_EVERY));
}

#[test]
fn a_clock_set_back_makes_no_wait_longer_than_it_was_to_be() {
    // Resting, and in a pass between full passes that goes on as the clock is set back.
    let mut resting = reading_inbox();
    finish(&mut resting, at(3600));
    let mut between = resting.clone();
    step(&mut between, pushed(inbox()), at(3601));
    for mut state in [resting, between] {
        assert_eq!(step(&mut state, Event::Tick, at(0)), Effect::None);
        step(&mut state, synced(Rest::Nothing), at(1));
        assert_eq!(state.next_tick(), Some(at(0) + FULL_PASS_EVERY));
    }

    let mut state = paused_from(3600, 3630, offline(), 1);
    assert_eq!(step(&mut state, Event::Tick, at(0)), Effect::None);
    assert_eq!(pause_left(&state, at(0)), offline().pause_after(1));
    assert_eq!(step(&mut state, Event::Reconnect, at(5)), Effect::List { hurry: true }, "tried again soon");
}

/// The Archive Ore offered was made meanwhile, say, and is called otherwise now.
#[test]
fn a_scope_listed_no_more_is_read_no_more_and_nothing_failed() {
    let mut state = reading_inbox();
    assert_eq!(step(&mut state, synced(Rest::Nothing), at(2)), sync(archive()));
    assert_eq!(step(&mut state, UNLISTED, at(3)), Effect::List { hurry: false });
    assert_eq!(step(&mut state, Event::Listed(vec![inbox()]), at(4)), Effect::Changed);
    assert_eq!(state.status(), Status::Updated(Some(at(4))));
}
