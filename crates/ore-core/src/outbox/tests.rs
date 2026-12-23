use super::*;

fn at(seconds: i64) -> Timestamp {
    Timestamp::from_second(1_796_428_800 + seconds).unwrap()
}

fn held() -> Phase {
    Phase::Held { until: at(5) }
}

/// A message that went out at 0 and failed its first try for now.
fn retrying() -> Phase {
    Phase::Retrying { at: at(15), tries: 1, error: "No connection.".to_owned(), maybe_sent: false }
}

fn unsent(maybe_sent: bool) -> Phase {
    Phase::Unsent { tries: 2, error: "Mailbox full.".to_owned(), maybe_sent }
}

/// `phase` moved on by `event`, and what that asked for.
fn stepped(mut phase: Phase, event: Event) -> (Phase, Effect) {
    let effect = step(&mut phase, event);
    (phase, effect)
}

#[test]
fn a_message_is_held_then_goes_once_its_hold_ends() {
    assert_eq!(stepped(held(), Event::Tick(at(4))), (held(), Effect::None), "still held");
    assert_eq!(stepped(held(), Event::Tick(at(5))), (Phase::Sending { tries: 1, maybe_sent: false }, Effect::Send));
    assert_eq!(held().due(), Some(at(5)));
    assert_eq!(Phase::Sending { tries: 1, maybe_sent: false }.due(), None, "on its way, the clock moves it no further");
}

#[test]
fn closing_sends_what_is_held_and_leaves_the_rest_as_they_are() {
    assert_eq!(
        stepped(held(), Event::Closing),
        (Phase::Sending { tries: 1, maybe_sent: false }, Effect::Send),
        "past taking back"
    );
    for phase in [Phase::Sending { tries: 1, maybe_sent: false }, retrying(), unsent(true)] {
        assert_eq!(stepped(phase.clone(), Event::Closing), (phase, Effect::None), "not the person's hold");
    }
}

#[test]
fn a_message_is_taken_back_only_while_it_is_held() {
    assert_eq!(stepped(held(), Event::TakeBack).1, Effect::Removed);
    let sending = Phase::Sending { tries: 1, maybe_sent: false };
    assert_eq!(stepped(sending.clone(), Event::TakeBack), (sending, Effect::None), "too late");
    assert_eq!(stepped(retrying(), Event::TakeBack).1, Effect::None, "withdrawn, not taken back");
}

#[test]
fn the_server_taking_a_message_on_its_way_delivers_it() {
    assert_eq!(stepped(Phase::Sending { tries: 3, maybe_sent: false }, Event::Sent).1, Effect::Delivered);
    assert_eq!(stepped(held(), Event::Sent), (held(), Effect::None), "nothing was on its way");
}

#[test]
fn a_message_tried_whose_copy_its_server_has_went_whatever_was_said_to_its_tries() {
    let again = Phase::Sending { tries: 2, maybe_sent: true };
    for phase in [again, retrying(), unsent(true), unsent(false)] {
        assert_eq!(stepped(phase.clone(), Event::Found).1, Effect::Delivered, "{phase:?}");
    }
    for phase in [held(), scheduled()] {
        assert_eq!(stepped(phase.clone(), Event::Found), (phase, Effect::None), "it was never handed over");
    }
}

#[test]
fn a_try_that_fails_for_now_is_made_again_later_each_time() {
    let failed = || Event::Failed(Failure::Later("Server busy.".to_owned()), at(1000));
    let mut waits = Vec::new();
    for tries in 1..=11 {
        let (phase, effect) = stepped(Phase::Sending { tries, maybe_sent: false }, failed());
        assert_eq!(effect, Effect::Changed);
        let Phase::Retrying { at: next, tries: kept, error, .. } = phase else { panic!("waits for another try") };
        assert_eq!((kept, error.as_str()), (tries, "Server busy."));
        waits.push(next.as_second() - at(1000).as_second());
    }
    assert_eq!(waits, [15, 30, 60, 120, 240, 480, 960, 1920, 3600, 3600, 3600], "doubling, up to an hour");

    assert_eq!(stepped(retrying(), Event::Tick(at(14))).1, Effect::None, "not yet");
    assert_eq!(
        stepped(retrying(), Event::Tick(at(15))),
        (Phase::Sending { tries: 2, maybe_sent: false }, Effect::Send)
    );
}

#[test]
fn only_a_message_waiting_to_be_tried_again_goes_sooner_once_the_way_is_open() {
    let due = Phase::Retrying { at: at(7), tries: 1, error: "No connection.".to_owned(), maybe_sent: false };
    assert_eq!(stepped(retrying(), Event::Hurry(at(7))), (due, Effect::Changed), "its tries still count");
    assert_eq!(stepped(retrying(), Event::Hurry(at(15))), (retrying(), Effect::None), "due already");
    for phase in [held(), scheduled(), Phase::Sending { tries: 1, maybe_sent: false }, unsent(true)] {
        assert_eq!(stepped(phase.clone(), Event::Hurry(at(1))), (phase, Effect::None), "not waiting for the way");
    }
}

#[test]
fn a_message_refused_for_good_or_maybe_arrived_waits_for_the_person() {
    let refused = Event::Failed(Failure::Refused("Mailbox full.".to_owned()), at(9));
    assert_eq!(stepped(Phase::Sending { tries: 2, maybe_sent: false }, refused), (unsent(false), Effect::Changed));
    let lost = Event::Failed(Failure::Uncertain("Mailbox full.".to_owned()), at(9));
    assert_eq!(stepped(Phase::Sending { tries: 2, maybe_sent: false }, lost), (unsent(true), Effect::Changed));

    assert_eq!(stepped(unsent(false), Event::Tick(at(999_999))).1, Effect::None, "never tried again on its own");
    assert_eq!(unsent(true).due(), None);
}

#[test]
fn a_message_that_may_have_arrived_still_may_whatever_is_said_to_the_tries_after() {
    let again = Phase::Sending { tries: 3, maybe_sent: true };
    let refused = Event::Failed(Failure::Refused("Mailbox full.".to_owned()), at(9));
    let (phase, _) = stepped(again.clone(), refused.clone());
    assert_eq!(phase, Phase::Unsent { tries: 3, error: "Mailbox full.".to_owned(), maybe_sent: true });

    let (waiting, _) = stepped(again, Event::Failed(Failure::Later("Server busy.".to_owned()), at(9)));
    assert!(waiting.maybe_sent());
    let (hurried, _) = stepped(waiting, Event::Hurry(at(10)));
    let (sending, _) = stepped(hurried, Event::Tick(at(10)));
    assert_eq!(sending, Phase::Sending { tries: 4, maybe_sent: true });
    assert!(stepped(sending, refused).0.maybe_sent());
}

#[test]
fn what_takes_requests_is_what_can_be_withdrawn_or_sent_now() {
    let sending = Phase::Sending { tries: 2, maybe_sent: false };
    for phase in [held(), scheduled(), sending, retrying(), unsent(false), unsent(true)] {
        assert_eq!(phase.takes_requests(), stepped(phase.clone(), Event::Withdraw).1 == Effect::Removed, "{phase:?}");
        assert_eq!(phase.takes_requests(), stepped(phase.clone(), Event::SendNow).1 == Effect::Send, "{phase:?}");
    }
}

#[test]
fn the_person_sends_a_failed_message_now_or_withdraws_it() {
    assert_eq!(
        stepped(retrying(), Event::SendNow),
        (Phase::Sending { tries: 2, maybe_sent: false }, Effect::Send),
        "Try Now"
    );
    assert_eq!(
        stepped(unsent(true), Event::SendNow),
        (Phase::Sending { tries: 3, maybe_sent: true }, Effect::Send),
        "Send Again"
    );
    assert_eq!(stepped(held(), Event::SendNow).1, Effect::None, "its hold is the person's own");

    assert_eq!(stepped(retrying(), Event::Withdraw).1, Effect::Removed);
    assert_eq!(stepped(unsent(false), Event::Withdraw).1, Effect::Removed);
    assert_eq!(stepped(held(), Event::Withdraw).1, Effect::None, "taken back, not withdrawn");
    assert_eq!(stepped(Phase::Sending { tries: 1, maybe_sent: false }, Event::Withdraw).1, Effect::None, "on its way");
}

#[test]
fn only_a_try_that_failed_makes_a_message_late() {
    assert!(!held().has_failed());
    assert!(!Phase::Sending { tries: 1, maybe_sent: false }.has_failed(), "on its first try");
    assert!(Phase::Sending { tries: 2, maybe_sent: false }.has_failed(), "tried again");
    assert!(retrying().has_failed());
    assert!(unsent(false).has_failed());
}

#[test]
fn a_try_cut_short_when_ore_closed_may_have_arrived() {
    let reopened = Phase::Sending { tries: 2, maybe_sent: false }.reopened();
    let Phase::Unsent { tries: 2, maybe_sent: true, error } = reopened else { panic!("waits for the person") };
    assert_eq!(error, "Ore closed before the server answered.");
    for phase in [held(), retrying(), unsent(false)] {
        assert_eq!(phase.clone().reopened(), phase, "the rest wait as they were");
    }
}

fn scheduled() -> Phase {
    Phase::Scheduled { at: at(86_400) }
}

#[test]
fn a_scheduled_message_waits_for_its_time_even_through_ore_closing() {
    assert_eq!(scheduled().due(), Some(at(86_400)));
    assert!(!scheduled().has_failed(), "on time, not late");
    assert_eq!(stepped(scheduled(), Event::Tick(at(86_399))).1, Effect::None, "not yet");
    assert_eq!(
        stepped(scheduled(), Event::Tick(at(86_400))),
        (Phase::Sending { tries: 1, maybe_sent: false }, Effect::Send)
    );
    assert_eq!(stepped(scheduled(), Event::Closing), (scheduled(), Effect::None), "it keeps its time");
    assert_eq!(scheduled().reopened(), scheduled(), "and has it again when Ore opens");
}

#[test]
fn the_person_sends_a_scheduled_message_now_or_takes_it_back() {
    assert_eq!(
        stepped(scheduled(), Event::SendNow),
        (Phase::Sending { tries: 1, maybe_sent: false }, Effect::Send),
        "Send Now"
    );
    assert_eq!(stepped(scheduled(), Event::TakeBack).1, Effect::Removed, "Undo");
    assert_eq!(stepped(scheduled(), Event::Withdraw).1, Effect::Removed, "Edit, Discard");
    assert!(scheduled().can_take_back() && held().can_take_back());
    assert!(!Phase::Sending { tries: 1, maybe_sent: false }.can_take_back() && !retrying().can_take_back());
}
