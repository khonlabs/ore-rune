use super::*;

fn at(seconds: i64) -> Timestamp {
    Timestamp::from_second(1_796_428_800 + seconds).unwrap()
}

fn held() -> Phase {
    Phase::Held { until: at(5) }
}

/// A message that went out at 0 and failed its first try for now.
fn retrying() -> Phase {
    Phase::Retrying {
        at: at(15),
        tries: 1,
        error: "No connection.".to_owned(),
        earlier: Earlier::Unsent,
        left: Left::Nothing,
    }
}

fn unsent(maybe_sent: bool) -> Phase {
    Phase::Unsent { tries: 2, error: "Mailbox full.".to_owned(), maybe_sent, left: Left::Nothing }
}

/// On its way, its server handed it whole.
fn whole(tries: u32, maybe_sent: bool) -> Phase {
    Phase::Sending { tries, maybe_sent, name: None }
}

/// Being made ready on its server, `left` of an earlier try being there.
fn preparing(tries: u32, maybe_sent: bool, left: Left) -> Phase {
    Phase::Preparing { tries, earlier: Earlier::risked(maybe_sent), left }
}

/// What its server calls the message.
fn name() -> RemoteRef {
    RemoteRef::new("AAk1")
}

/// On its way by the name its server gave it.
fn sending(tries: u32, maybe_sent: bool) -> Phase {
    Phase::Sending { tries, maybe_sent, name: Some(name()) }
}

fn later(why: &str) -> Failed {
    Failure::Later(why.to_owned()).into()
}

fn refused_for(why: &str) -> Failed {
    Failure::Refused(why.to_owned()).into()
}

fn lost(why: &str) -> Failed {
    Failure::Uncertain(why.to_owned()).into()
}

/// `phase` moved on by `event`, and what that asked for, where the server names a message first.
fn stepped(phase: Phase, event: Event) -> (Phase, Effect) {
    stepped_by(Delivery::Named, phase, event)
}

/// The same where the server takes mail by `delivery`.
fn stepped_by(delivery: Delivery, mut phase: Phase, event: Event) -> (Phase, Effect) {
    let effect = step(&mut phase, event, delivery);
    (phase, effect)
}

#[test]
fn a_message_is_held_then_goes_once_its_hold_ends() {
    assert_eq!(stepped(held(), Event::Tick(at(4))), (held(), Effect::None), "still held");
    assert_eq!(stepped(held(), Event::Tick(at(5))), (preparing(1, false, Left::Nothing), Effect::HandOver));
    for delivery in [Delivery::Kept, Delivery::Untold] {
        assert_eq!(stepped_by(delivery, held(), Event::Tick(at(5))), (whole(1, false), Effect::HandOver), "whole");
    }
    assert_eq!(held().due(), Some(at(5)));
    assert_eq!(whole(1, false).due(), None, "on its way, the clock moves it no further");
}

#[test]
fn closing_ends_the_hold_of_what_is_held_and_leaves_the_rest_as_they_are() {
    let (due, effect) = stepped(held(), Event::Closing(at(2)));
    assert_eq!((due.due(), effect), (Some(at(2)), Effect::Changed), "past taking back");
    assert_eq!(stepped(held(), Event::Closing(at(9))), (held(), Effect::None), "due already");
    for phase in [whole(1, false), retrying(), unsent(true)] {
        assert_eq!(stepped(phase.clone(), Event::Closing(at(2))), (phase, Effect::None), "not the person's hold");
    }
}

#[test]
fn a_clock_set_back_keeps_nothing_waiting_longer_than_it_was_to() {
    let day_before = at(-86_400);
    let held_on = stepped(held(), Event::Tick(day_before)).0;
    assert_eq!(held_on.due(), Some(day_before + LONGEST_HOLD));
    assert_eq!(stepped(held_on.clone(), Event::Tick(day_before)), (held_on, Effect::None), "and goes then");

    assert_eq!(stepped(retrying(), Event::Tick(day_before)).0.due(), Some(day_before + SignedDuration::from_secs(15)));
    let looked_for = Phase::Settling {
        tries: 1,
        maybe_sent: false,
        name: Some(name()),
        error: "No answer.".to_owned(),
        looks: found_nothing(1),
        stage: Stage::first(at(15)),
    };
    assert_eq!(stepped(looked_for, Event::Tick(day_before)).0.due(), Some(day_before + LONGEST_LOOK));
    let chosen = stepped(scheduled(), Event::Tick(day_before));
    assert_eq!(chosen, (scheduled(), Effect::None), "but what the person chose the time of");
}

#[test]
fn a_message_its_server_wouldnt_let_ore_send_is_tried_seldom_until_the_person_signs_in() {
    for delivery in [Delivery::Named, Delivery::Untold] {
        let going = stepped_by(delivery, held(), Event::Tick(at(5))).0;
        let refused = Failed::from(Failure::SignIn("Wrong password.".to_owned()));
        let barred = stepped_by(delivery, going, Event::Failed(refused, at(6))).0;
        assert_eq!(barred.due(), Some(at(6) + LONGEST_WAIT), "over and over, it could lock the account");
        assert_eq!(stepped_by(delivery, barred.clone(), Event::Tick(at(7))), (barred.clone(), Effect::None));
        assert_eq!(stepped_by(delivery, barred, Event::Hurry(at(60))).0.due(), Some(at(60)));
    }
}

#[test]
fn a_message_is_taken_back_only_while_it_is_held() {
    assert_eq!(stepped(held(), Event::TakeBack).1, Effect::Removed);
    assert_eq!(stepped(whole(1, false), Event::TakeBack), (whole(1, false), Effect::None), "too late");
    assert_eq!(stepped(retrying(), Event::TakeBack).1, Effect::None, "withdrawn, not taken back");
}

#[test]
fn the_server_taking_a_message_on_its_way_delivers_it() {
    assert_eq!(stepped(whole(3, false), Event::Sent).1, Effect::Delivered);
    assert_eq!(stepped(held(), Event::Sent), (held(), Effect::None), "nothing was on its way");
}

#[test]
fn a_message_tried_whose_copy_its_server_has_went_whatever_was_said_to_its_tries() {
    let again = whole(2, true);
    for phase in [again, retrying(), unsent(true), unsent(false)] {
        assert_eq!(stepped(phase.clone(), Event::Found(name())).1, Effect::Delivered, "{phase:?}");
    }
    for phase in [held(), scheduled()] {
        assert_eq!(stepped(phase.clone(), Event::Found(name())), (phase, Effect::None), "it was never handed over");
    }
}

#[test]
fn a_try_that_fails_for_now_is_made_again_later_each_time() {
    let failed = || Event::Failed(later("Server busy."), at(1000));
    let mut waits = Vec::new();
    for tries in 1..=11 {
        let (phase, effect) = stepped(whole(tries, false), failed());
        assert_eq!(effect, Effect::Changed);
        let Phase::Retrying { at: next, tries: kept, error, .. } = phase else { panic!("waits for another try") };
        assert_eq!((kept, error.as_str()), (tries, "Server busy."));
        waits.push(next.as_second() - at(1000).as_second());
    }
    assert_eq!(waits, [15, 30, 60, 120, 240, 480, 960, 1920, 3600, 3600, 3600], "doubling, up to an hour");

    assert_eq!(stepped(retrying(), Event::Tick(at(14))).1, Effect::None, "not yet");
    assert_eq!(stepped(retrying(), Event::Tick(at(15))), (preparing(2, false, Left::Nothing), Effect::HandOver));
}

#[test]
fn only_a_message_waiting_to_be_tried_again_goes_sooner_once_the_way_is_open() {
    let due = Phase::Retrying {
        at: at(7),
        tries: 1,
        error: "No connection.".to_owned(),
        earlier: Earlier::Unsent,
        left: Left::Nothing,
    };
    assert_eq!(stepped(retrying(), Event::Hurry(at(7))), (due, Effect::Changed), "its tries still count");
    assert_eq!(stepped(retrying(), Event::Hurry(at(15))), (retrying(), Effect::None), "due already");
    for phase in [held(), scheduled(), whole(1, false), unsent(true)] {
        assert_eq!(stepped(phase.clone(), Event::Hurry(at(1))), (phase, Effect::None), "not waiting for the way");
    }
}

#[test]
fn a_message_refused_for_good_or_maybe_arrived_waits_for_the_person() {
    let refused = Event::Failed(refused_for("Mailbox full."), at(9));
    assert_eq!(stepped(whole(2, false), refused), (unsent(false), Effect::Changed));
    let lost = Event::Failed(lost("Mailbox full."), at(9));
    let (phase, effect) = stepped_by(Delivery::Untold, whole(2, false), lost);
    assert_eq!((phase, effect), (unsent(true), Effect::Changed), "no one can tell");

    assert_eq!(stepped(unsent(false), Event::Tick(at(999_999))).1, Effect::None, "never tried again on its own");
    assert_eq!(unsent(true).due(), None);
}

#[test]
fn a_message_that_may_have_arrived_still_may_whatever_is_said_to_the_tries_after() {
    let again = whole(3, true);
    let refused = Event::Failed(refused_for("Mailbox full."), at(9));
    let (phase, _) = stepped(again.clone(), refused.clone());
    assert_eq!(
        phase,
        Phase::Unsent { tries: 3, error: "Mailbox full.".to_owned(), maybe_sent: true, left: Left::Nothing }
    );

    let (waiting, _) = stepped(again, Event::Failed(later("Server busy."), at(9)));
    assert!(waiting.maybe_sent());
    let (hurried, _) = stepped(waiting, Event::Hurry(at(10)));
    let (again, _) = stepped_by(Delivery::Untold, hurried, Event::Tick(at(10)));
    assert_eq!(again, whole(4, true));
    assert!(stepped(again, refused).0.maybe_sent());
}

#[test]
fn what_takes_requests_is_what_can_be_withdrawn_or_sent_now() {
    let on_their_way = [preparing(1, false, Left::Nothing), whole(2, false), sending(1, false), settling(0)];
    for phase in on_their_way.into_iter().chain([held(), scheduled(), retrying(), unsent(false), unsent(true)]) {
        assert_eq!(phase.takes_requests(), stepped(phase.clone(), Event::Withdraw).1 == Effect::Removed, "{phase:?}");
        let asked = stepped(phase.clone(), Event::SendNow(at(1))).1;
        assert_eq!(phase.takes_requests(), asked == Effect::Changed, "{phase:?}");
    }
}

#[test]
fn the_person_sends_a_failed_message_now_or_withdraws_it() {
    let asked = |phase: Phase| {
        let (due, effect) = stepped(phase, Event::SendNow(at(9)));
        assert_eq!((due.due(), effect), (Some(at(9)), Effect::Changed), "due, for once the server is free");
        stepped(due, Event::Tick(at(9)))
    };
    assert_eq!(asked(retrying()), (preparing(2, false, Left::Nothing), Effect::HandOver), "Try Now");
    assert_eq!(asked(unsent(true)), (preparing(3, true, Left::Nothing), Effect::HandOver), "Send Again");
    assert_eq!(stepped(held(), Event::SendNow(at(1))).1, Effect::None, "its hold is the person's own");

    assert_eq!(stepped(retrying(), Event::Withdraw).1, Effect::Removed);
    assert_eq!(stepped(unsent(false), Event::Withdraw).1, Effect::Removed);
    assert_eq!(stepped(held(), Event::Withdraw).1, Effect::None, "taken back, not withdrawn");
    assert_eq!(stepped(whole(1, false), Event::Withdraw).1, Effect::None, "on its way");
}

#[test]
fn only_a_try_that_failed_makes_a_message_late() {
    assert!(!held().has_failed());
    assert!(!whole(1, false).has_failed(), "on its first try");
    assert!(whole(2, false).has_failed(), "tried again");
    assert!(retrying().has_failed());
    assert!(unsent(false).has_failed());
}

#[test]
fn a_try_cut_short_when_ore_closed_may_have_arrived() {
    let reopened = whole(2, false).reopened(Delivery::Untold);
    let Phase::Unsent { tries: 2, maybe_sent: true, error, .. } = reopened else { panic!("waits for the person") };
    assert_eq!(error, "Ore closed before the server answered.");
    let reopened = whole(2, false).reopened(Delivery::Kept);
    assert!(matches!(reopened, Phase::Settling { name: None, looks: None, .. }), "looked for in Sent: {reopened:?}");
    for phase in [held(), retrying(), unsent(false)] {
        assert_eq!(phase.clone().reopened(Delivery::Named), phase, "the rest wait as they were");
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
    assert_eq!(stepped(scheduled(), Event::Tick(at(86_400))), (preparing(1, false, Left::Nothing), Effect::HandOver));
    assert_eq!(stepped(scheduled(), Event::Closing(at(9))), (scheduled(), Effect::None), "it keeps its time");
    assert_eq!(scheduled().reopened(Delivery::Named), scheduled(), "and has it again when Ore opens");
}

#[test]
fn the_person_sends_a_scheduled_message_now_or_takes_it_back() {
    let (due, _) = stepped(scheduled(), Event::SendNow(at(9)));
    assert_eq!(due, Phase::Scheduled { at: at(9) }, "Send Now");
    assert_eq!(stepped(due, Event::Tick(at(9))), (preparing(1, false, Left::Nothing), Effect::HandOver));
    assert_eq!(stepped(scheduled(), Event::TakeBack).1, Effect::Removed, "Undo");
    assert_eq!(stepped(scheduled(), Event::Withdraw).1, Effect::Removed, "Edit, Discard");
    assert!(scheduled().can_take_back() && held().can_take_back());
    assert!(!whole(1, false).can_take_back() && !retrying().can_take_back());
}

#[test]
fn a_message_is_made_ready_then_sent_as_it_was_named() {
    let ready = stepped(preparing(1, false, Left::Nothing), Event::Prepared(name()));
    assert_eq!(ready, (sending(1, false), Effect::HandOver));
    assert_eq!(ready.0.name(), Some(&name()));
    assert_eq!(stepped(held(), Event::Prepared(name())).1, Effect::None, "taken back meanwhile");
}

#[test]
fn a_message_that_couldnt_be_made_ready_hasnt_gone_whatever_came_of_the_try() {
    let half_made = || Some(Left::Spoiled(name()));
    let lost = Failed { why: Failure::Uncertain("No answer.".to_owned()), left: Some(Left::Unnamed) };
    let (phase, _) = stepped(preparing(1, false, Left::Nothing), Event::Failed(lost, at(0)));
    let error = "No answer.".to_owned();
    assert_eq!(phase, Phase::Retrying { at: at(15), tries: 1, error, earlier: Earlier::Unsent, left: Left::Unnamed });
    assert_eq!(stepped(phase, Event::Tick(at(15))).0, preparing(2, false, Left::Unnamed), "what it left goes first");

    let cut = Failed { why: Failure::Later("No connection.".to_owned()), left: half_made() };
    let (phase, _) = stepped(preparing(2, false, Left::Unnamed), Event::Failed(cut, at(0)));
    assert_eq!(phase.name(), Some(&name()));
    let again = stepped(phase, Event::Tick(at(30))).0;
    assert_eq!(again, preparing(3, false, Left::Spoiled(name())), "never sent as it is");

    let turned_away = stepped(preparing(3, true, Left::Spoiled(name())), Event::Failed(later("Server busy."), at(0))).0;
    let kept = matches!(&turned_away, Phase::Retrying { left, .. } if Some(left) == half_made().as_ref());
    assert!(kept, "as it was, for all the try says: {turned_away:?}");

    let refused = stepped(preparing(1, false, Left::Nothing), Event::Failed(refused_for("Mailbox full."), at(0))).0;
    assert!(matches!(refused, Phase::Unsent { maybe_sent: false, left: Left::Nothing, .. }), "{refused:?}");
}

/// The server being asked for the `tries`th time to make a message ready can't say whether an earlier try went,
/// at `now`, after `earlier`.
fn untold(tries: u32, earlier: Earlier, now: i64) -> Phase {
    let phase = Phase::Preparing { tries, earlier, left: Left::Spoiled(name()) };
    stepped(phase, Event::Failed(Failure::Untold("Backend Error".to_owned()).into(), at(now))).0
}

/// What `phase`, waiting for another try, knows of the earlier ones.
fn earlier(phase: &Phase) -> Earlier {
    let Phase::Retrying { earlier, .. } = phase else { panic!("waits for another try: {phase:?}") };
    *earlier
}

#[test]
fn a_message_its_server_cant_say_went_before_waits_half_an_hour_then_for_the_person() {
    // However often it was tried before, its server out of reach.
    for tried in [0, 20] {
        let (mut now, mut asked) = (0, 1);
        let mut phase = untold(tried + 1, Earlier::Unsent, now);
        while let Phase::Retrying { at: again, earlier, .. } = phase {
            assert!(phase.maybe_sent() && phase.is_unsettled() && phase.takes_requests());
            now = again.duration_since(at(0)).as_secs();
            asked += 1;
            phase = untold(tried + asked, earlier, now);
        }
        assert!((30 * 60..60 * 60).contains(&now), "asked {asked} times over {now} s");

        let (tries, error) = (tried + asked, "Backend Error".to_owned());
        assert_eq!(phase, Phase::Unsent { tries, error, maybe_sent: true, left: Left::Spoiled(name()) });
        let (again, _) = stepped(phase, Event::SendNow(at(now)));
        assert_eq!(stepped(again, Event::Tick(at(now))).0, preparing(tries + 1, true, Left::Spoiled(name())));
    }
}

#[test]
fn other_mail_going_has_a_server_asked_sooner_and_leaves_it_as_long_to_say() {
    let mut phase = untold(1, Earlier::Unsent, 0);
    for second in 1..100 {
        let (hurried, _) = stepped(phase, Event::Hurry(at(second)));
        assert_eq!(hurried.due(), Some(at(second)));
        phase = untold(1, earlier(&hurried), second);
    }
    // A clock set back in between doesn't have it asked for longer either.
    let set_back = untold(1, earlier(&phase), -3_600);
    assert_eq!(earlier(&set_back), Earlier::Untold(Untold { times: 101, since: at(-3_600) }));
    assert!(matches!(untold(1, earlier(&phase), 30 * 60), Phase::Unsent { maybe_sent: true, .. }));
}

#[test]
fn a_message_whose_server_cant_say_goes_at_once_as_the_person_has_it_go_all_the_same() {
    let waiting = untold(2, Earlier::Unsent, 0);
    assert_eq!(stepped(waiting.clone(), Event::Arrived).1, Effect::Delivered, "or it arrived, they say");
    let (again, effect) = stepped(waiting.clone(), Event::SendNow(at(1)));
    assert_eq!((effect, again.due(), earlier(&again)), (Effect::Changed, Some(at(1)), Earlier::Risked));
    assert_eq!(stepped(again, Event::Tick(at(1))).0, preparing(3, true, Left::Spoiled(name())));

    // Even as it is due.
    let (due, _) = stepped(waiting.clone(), Event::SendNow(at(1_000)));
    assert_eq!((due.due(), earlier(&due)), (waiting.due(), Earlier::Risked));
    // Kept from going since, it goes on being what they had go.
    let later = stepped(preparing(3, true, Left::Nothing), Event::Failed(later("Server busy."), at(2))).0;
    assert_eq!(earlier(&later), Earlier::Risked);
}

#[test]
fn a_message_its_server_cant_say_went_may_have_until_it_says() {
    let waiting = untold(1, Earlier::Unsent, 0);
    let (asked, _) = stepped(waiting.clone(), Event::Tick(at(15)));
    assert!(asked.is_under_way() && asked.is_unsettled());
    let (offline, _) = stepped(asked.clone(), Event::Failed(later("No connection."), at(16)));
    assert_eq!(earlier(&offline), earlier(&waiting), "not asked, it hasn't said");
    let (turned_away, _) = stepped(asked.clone(), Event::Failed(refused_for("Too large."), at(16)));
    assert!(matches!(turned_away, Phase::Unsent { maybe_sent: true, .. }), "{turned_away:?}");
    assert_eq!(stepped(asked, Event::Prepared(name())).0, sending(2, false), "none went");
}

#[test]
fn a_draft_turned_back_for_now_is_sent_again_by_its_name_and_one_refused_is_made_anew() {
    let (waiting, _) = stepped(sending(1, false), Event::Failed(later("Server busy."), at(0)));
    assert_eq!(stepped(waiting, Event::Tick(at(15))), (sending(2, false), Effect::HandOver));

    let (refused, _) = stepped(sending(1, false), Event::Failed(refused_for("Mailbox full."), at(0)));
    let due = stepped(refused.clone(), Event::SendNow(at(1))).0;
    let again = stepped(due, Event::Tick(at(1)));
    assert_eq!(again, (preparing(2, false, Left::Spoiled(name())), Effect::HandOver));
    assert_eq!(refused.leaves(None), Left::Spoiled(name()), "withdrawn, it leaves its draft");

    let cleared = Failed { left: Some(Left::Nothing), ..refused_for("Mailbox full.") };
    assert_eq!(stepped(sending(1, false), Event::Failed(cleared, at(0))).0.leaves(None), Left::Nothing);
}

/// The last `times` looks, which found nothing.
fn found_nothing(times: u32) -> Option<Looks> {
    (times > 0).then_some(Looks { found: Unclear::Nothing, times })
}

/// A message whose sending went unanswered at 0, found nowhere `times` times since, and being looked for again.
fn settling(times: u32) -> Phase {
    let (stage, looks) = (Stage::Asked { since: at(100), tries: 1 }, found_nothing(times));
    Phase::Settling { tries: 1, maybe_sent: false, name: Some(name()), error: "No answer.".to_owned(), looks, stage }
}

#[test]
fn a_draft_whose_sending_went_unanswered_is_looked_for_until_a_look_tells() {
    let (phase, effect) = stepped(sending(1, false), Event::Failed(lost("No answer."), at(0)));
    assert_eq!((effect, phase.due()), (Effect::Changed, Some(at(5))));
    assert!(phase.maybe_sent() && phase.has_failed() && !phase.takes_requests());
    assert_eq!(phase.name(), Some(&name()));
    assert_eq!(stepped(phase.clone(), Event::Tick(at(4))).1, Effect::None, "not yet");
    let (asked, effect) = stepped(phase, Event::Tick(at(5)));
    assert_eq!((effect, asked.due()), (Effect::HandOver, None), "its server is asked");

    assert_eq!(stepped(asked.clone(), Event::Sent).1, Effect::Delivered, "it says that it went");
    assert_eq!(stepped(asked, Event::Found(name())).1, Effect::Delivered, "or a sync brings it");
}

/// When `look`, found each time, settles a message lost at 0, and what it then is.
fn settled_by(look: Look) -> (i64, Phase) {
    let (mut phase, _) = stepped(sending(1, false), Event::Failed(lost("No answer."), at(0)));
    while let Phase::Settling { .. } = phase {
        let now = phase.due().unwrap();
        assert_eq!(step(&mut phase, Event::Tick(now), Delivery::Named), Effect::HandOver);
        assert_eq!(step(&mut phase, Event::Looked(look, now), Delivery::Named), Effect::Changed);
        if !matches!(phase, Phase::Settling { .. }) {
            return (now.duration_since(at(0)).as_secs(), phase);
        }
    }
    unreachable!("it was being settled")
}

#[test]
fn a_draft_still_there_a_minute_on_is_sent_again_by_the_same_name() {
    let (seconds, phase) = settled_by(Look::Unclear(Unclear::Draft));
    assert_eq!(seconds, 65);
    assert!(!phase.maybe_sent(), "it didn’t go");
    let due = phase.due().unwrap();
    assert_eq!(stepped(phase, Event::Tick(due)), (sending(2, false), Effect::HandOver));
}

#[test]
fn a_message_that_certainly_hasnt_gone_is_sent_again_at_the_first_look() {
    let (seconds, phase) = settled_by(Look::Unsent);
    assert_eq!(seconds, 5);
    assert!(!phase.maybe_sent());
    assert_eq!(stepped(phase, Event::Tick(at(20))), (sending(2, false), Effect::HandOver));
}

/// One handed whole to a server that keeps what it sends: only its copy in Sent tells.
#[test]
fn a_message_with_no_name_is_looked_for_in_sent_then_waits_for_the_person() {
    let lost = Event::Failed(lost("No answer."), at(0));
    let (mut phase, _) = stepped_by(Delivery::Kept, whole(1, false), lost);
    let mut looks = 0;
    while let Phase::Settling { name: None, .. } = phase {
        let now = phase.due().unwrap();
        assert_eq!(step(&mut phase, Event::Tick(now), Delivery::Kept), Effect::HandOver);
        assert_eq!(stepped(phase.clone(), Event::Sent).1, Effect::Delivered, "found there");
        step(&mut phase, Event::Looked(Look::Unclear(Unclear::Nothing), now), Delivery::Kept);
        looks += 1;
    }
    let error = "No answer.".to_owned();
    assert_eq!((looks, phase), (5, Phase::Unsent { tries: 1, error, maybe_sent: true, left: Left::Nothing }));
}

#[test]
fn a_message_found_nowhere_for_ten_minutes_waits_for_the_person() {
    let (seconds, phase) = settled_by(Look::Unclear(Unclear::Nothing));
    assert_eq!(seconds, 605);
    let error = "No answer.".to_owned();
    let left = Left::Spoiled(name());
    assert_eq!(phase, Phase::Unsent { tries: 1, error, maybe_sent: true, left: left.clone() });
    let due = stepped(phase, Event::SendNow(at(700))).0;
    let again = stepped(due, Event::Tick(at(700))).0;
    assert_eq!(again, preparing(2, true, left), "looked for once more before it is made anew");
}

#[test]
fn a_message_its_server_is_at_is_given_a_day() {
    let (seconds, phase) = settled_by(Look::Unclear(Unclear::Going));
    assert!((23 * 3600..25 * 3600).contains(&seconds), "{seconds}");
    assert!(matches!(phase, Phase::Unsent { maybe_sent: true, .. }), "never sent again beside it: {phase:?}");
}

/// Its server is gone for good, say: the text is the person's, to change or to keep.
#[test]
fn a_message_no_one_can_ask_after_for_a_day_is_given_back_to_the_person() {
    let (mut phase, _) = stepped(sending(1, false), Event::Failed(lost("No answer."), at(0)));
    let mut now = at(0);
    while let Phase::Settling { .. } = phase {
        assert!(!phase.takes_requests());
        now = phase.due().unwrap();
        step(&mut phase, Event::Tick(now), Delivery::Named);
        step(&mut phase, Event::Looked(Look::Unanswered, now), Delivery::Named);
    }
    let hours = now.duration_since(at(0)).as_hours();
    assert!((23..26).contains(&hours), "{hours}");
    let error = "No answer.".to_owned();
    assert_eq!(phase, Phase::Unsent { tries: 1, error, maybe_sent: true, left: Left::Spoiled(name()) });
    assert!(phase.takes_requests());
}

/// Outlook sends in its own time: a message that it was at is for a while found nowhere, then in Sent.
#[test]
fn what_a_look_finds_has_its_own_time_whatever_the_looks_before_it_found() {
    for (first, times) in [(Unclear::Going, 20), (Unclear::Draft, 2)] {
        let (mut phase, _) = stepped(sending(1, false), Event::Failed(lost("No answer."), at(0)));
        let mut look = |found| {
            let now = phase.due().expect("it is looked for");
            step(&mut phase, Event::Tick(now), Delivery::Named);
            step(&mut phase, Event::Looked(Look::Unclear(found), now), Delivery::Named);
            matches!(phase, Phase::Settling { .. }).then_some(now)
        };
        let was_there = (0..times).map(|_| look(first)).last().flatten().unwrap();
        let mut last = was_there;
        let looks = std::iter::from_fn(|| look(Unclear::Nothing)).inspect(|now| last = *now).count();
        assert_eq!(looks + 1, 5, "after {first:?}");
        assert!(last.duration_since(was_there) > SignedDuration::from_mins(3), "after {first:?}");
        assert!(phase.takes_requests());
    }
}

#[test]
fn a_message_no_one_can_ask_after_until_the_person_signs_in_waits_for_that() {
    let (mut phase, _) = stepped(sending(1, false), Event::Failed(lost("No answer."), at(0)));
    let mut now = at(0);
    for hour in 0..100 {
        now = phase.due().unwrap();
        assert_eq!(step(&mut phase, Event::Tick(now), Delivery::Named), Effect::HandOver);
        assert_eq!(step(&mut phase, Event::Looked(Look::Barred, now), Delivery::Named), Effect::Changed);
        assert_eq!(phase.due(), Some(now + LONGEST_WAIT), "seldom, as its server may lock the account: {hour}");
    }
    let (signed_in, _) = stepped(phase, Event::Hurry(now));
    assert_eq!(signed_in.due(), Some(now), "at once");
    let (asked, _) = stepped(signed_in, Event::Tick(now));
    let (unanswered, _) = stepped(asked, Event::Looked(Look::Unanswered, now));
    assert_eq!(unanswered.due(), Some(now + wait_after(2)), "none of those counts");
}

#[test]
fn a_look_that_couldnt_be_made_tells_nothing_and_is_made_again_once_the_way_is_open() {
    let (offline, _) = stepped(settling(4), Event::Looked(Look::Unanswered, at(100)));
    assert!(matches!(offline, Phase::Settling { looks: Some(Looks { times: 4, .. }), .. }), "{offline:?}");
    assert_eq!(offline.due(), Some(at(115)));
    let (hurried, _) = stepped(offline, Event::Hurry(at(101)));
    assert_eq!(hurried.due(), Some(at(101)));

    let (told, _) = stepped(settling(0), Event::Looked(Look::Unclear(Unclear::Nothing), at(100)));
    assert_eq!(stepped(told.clone(), Event::Hurry(at(101))), (told, Effect::None), "it waits for its server");
    assert_eq!(stepped(held(), Event::Looked(Look::Unclear(Unclear::Draft), at(100))).1, Effect::None);
}

#[test]
fn what_was_being_made_ready_as_ore_closed_goes_on_and_what_was_being_sent_is_looked_for() {
    let reopened = |phase: Phase| phase.reopened(Delivery::Named);
    let first = reopened(preparing(1, false, Left::Nothing));
    assert!(!first.maybe_sent(), "it certainly hadn’t gone");
    let due = first.due().unwrap();
    assert_eq!(
        stepped(first, Event::Tick(due.max(at(0)))).0,
        preparing(2, false, Left::Unnamed),
        "one may have been made"
    );
    let left = reopened(preparing(2, false, Left::Spoiled(name())));
    assert_eq!(left.name(), Some(&name()), "what it was to take away first, it still is");

    let sent = reopened(sending(1, false));
    let Phase::Settling { name: Some(ref by), looks: None, ref error, .. } = sent else { panic!("lost: {sent:?}") };
    assert_eq!((by, error.as_str()), (&name(), "Ore closed before the server answered."));
    assert_eq!(stepped(sent, Event::Tick(at(0))).1, Effect::HandOver, "at once");

    let looked_for = reopened(settling(2));
    assert!(
        matches!(looked_for, Phase::Settling { looks: Some(Looks { times: 2, .. }), .. })
            && looked_for.due() == Some(at(100))
    );
}

#[test]
fn a_message_leaves_what_its_server_may_have_of_it_beside_the_copy_that_went() {
    let another = RemoteRef::new("AAk2");
    for nothing_there in [held(), retrying(), whole(1, true)] {
        assert_eq!(nothing_there.leaves(Some(&another)), Left::Nothing);
    }
    for by_name in [sending(1, false), settling(0)] {
        assert_eq!(by_name.clone().leaves(Some(&name())), Left::Nothing, "it went by that name");
        assert_eq!(by_name.leaves(Some(&another)), Left::Spoiled(name()), "an earlier try went, and this is a draft");
    }
    assert_eq!(preparing(1, false, Left::Nothing).leaves(None), Left::Unnamed, "one may be made of it yet");
    assert_eq!(preparing(2, true, Left::Spoiled(name())).leaves(Some(&name())), Left::Unnamed, "another may");
    assert_eq!(preparing(2, true, Left::Spoiled(name())).leaves(Some(&another)), Left::Spoiled(name()));
}
