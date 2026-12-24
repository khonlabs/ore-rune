use super::testing::Stopwatch;
use super::*;
use crate::standing::LONGEST_HOLD;

fn secs(secs: u64) -> Duration {
    Duration::from_secs(secs)
}

/// A budget of 100 units a minute.
const HUNDRED: Budget = Budget { units: 100, window: Duration::from_secs(60) };

fn allowance() -> Allowance {
    Allowance::new(HUNDRED)
}

/// A request of the person's costing `units`, asking to go at `now` for the first time.
fn ask(allowance: &mut Allowance, units: Units, now: u64) -> Effect {
    let ask = allowance.ask(units, Priority::Person);
    step(allowance, Event::Asking(ask), secs(now))
}

#[test]
fn ore_spends_nine_tenths_of_a_quota_a_minute() {
    assert_eq!(Budget::under(6_000), Budget { units: 5_400, window: secs(60) });
    assert_eq!(Budget::under(600).units, 540);
}

#[test]
fn requests_go_while_the_minute_just_gone_has_room_for_them() {
    let mut allowance = allowance();
    assert_eq!(ask(&mut allowance, 60, 0), Effect::Send);
    assert_eq!(ask(&mut allowance, 40, 10), Effect::Send, "the budget, all of it");
    let waiting = allowance.ask(80, Priority::Person);
    assert_eq!(
        step(&mut allowance, Event::Asking(waiting), secs(20)),
        Effect::Wait(secs(50)),
        "until the 40 has left too: 40 units are in the window until then"
    );
    assert_eq!(step(&mut allowance, Event::Asking(waiting), secs(69)), Effect::Wait(secs(1)));
    assert_eq!(step(&mut allowance, Event::Asking(waiting), secs(70)), Effect::Send);
}

#[test]
fn a_request_dearer_than_the_whole_budget_goes_once_the_window_is_empty() {
    let mut allowance = allowance();
    assert_eq!(ask(&mut allowance, 10, 0), Effect::Send);
    let dear = allowance.ask(500, Priority::Person);
    assert_eq!(step(&mut allowance, Event::Asking(dear), secs(1)), Effect::Wait(secs(59)));
    assert_eq!(step(&mut allowance, Event::Asking(dear), secs(60)), Effect::Send);
    assert_eq!(ask(&mut allowance, 1, 61), Effect::Wait(secs(59)), "it spent the budget");
}

/// However much Ore reads for its own sake, a third of the budget is left for the person.
#[test]
fn what_ore_reads_on_its_own_leaves_the_person_room() {
    let mut allowance = allowance();
    let in_background = |allowance: &mut Allowance, units, now| {
        let ask = allowance.ask(units, Priority::Background);
        step(allowance, Event::Asking(ask), secs(now))
    };
    assert_eq!(in_background(&mut allowance, 40, 0), Effect::Send);
    assert_eq!(in_background(&mut allowance, 40, 1), Effect::Wait(secs(59)));
    assert_eq!(ask(&mut allowance, 30, 2), Effect::Send, "at once");
    assert_eq!(ask(&mut allowance, 30, 3), Effect::Send);
    let wait = Effect::Wait(secs(59));
    assert_eq!(in_background(&mut allowance, 1, 4), wait, "until all that went has left: the 40 goes before it");
}

#[test]
fn the_persons_requests_go_before_those_ore_makes_on_its_own() {
    let mut allowance = allowance();
    assert_eq!(ask(&mut allowance, 90, 0), Effect::Send);
    let background = allowance.ask(60, Priority::Background);
    assert_eq!(step(&mut allowance, Event::Asking(background), secs(1)), Effect::Wait(secs(59)));
    let person = allowance.ask(50, Priority::Person);
    assert_eq!(step(&mut allowance, Event::Asking(person), secs(2)), Effect::Wait(secs(58)));

    assert_eq!(step(&mut allowance, Event::Asking(background), secs(60)), Effect::Wait(BEAT), "it woke first");
    assert_eq!(step(&mut allowance, Event::Asking(person), secs(60)), Effect::Send);
    assert_eq!(step(&mut allowance, Event::Asking(background), secs(61)), Effect::Wait(secs(59)));
    assert_eq!(step(&mut allowance, Event::Asking(background), secs(120)), Effect::Send);
}

/// Small requests that keep finding room would keep a large one waiting for ever.
#[test]
fn a_large_request_never_waits_behind_small_ones_asked_after_it() {
    let mut allowance = allowance();
    assert_eq!(ask(&mut allowance, 30, 0), Effect::Send);
    assert_eq!(ask(&mut allowance, 30, 30), Effect::Send);
    let large = allowance.ask(60, Priority::Person);
    assert_eq!(step(&mut allowance, Event::Asking(large), secs(31)), Effect::Wait(secs(29)));
    let small = allowance.ask(20, Priority::Person);
    let waits = step(&mut allowance, Event::Asking(small), secs(32));
    assert_eq!(waits, Effect::Wait(secs(58)), "there is room for it, and not for both");
    assert_eq!(step(&mut allowance, Event::Asking(large), secs(60)), Effect::Send);
    assert_eq!(ask(&mut allowance, 5, 61), Effect::Wait(secs(29)), "in its turn, after the 20");
    assert_eq!(step(&mut allowance, Event::Asking(small), secs(90)), Effect::Send);
}

#[test]
fn a_small_request_goes_at_once_when_there_is_room_for_those_before_it_too() {
    let mut allowance = allowance();
    let large = allowance.ask(60, Priority::Person);
    step(&mut allowance, Event::Throttled { sent: secs(0), asked: None }, secs(0));
    assert_eq!(step(&mut allowance, Event::Asking(large), secs(0)), Effect::Wait(secs(1)));
    assert_eq!(ask(&mut allowance, 40, 1), Effect::Send, "woken before the 60, whose room it leaves");
    assert_eq!(step(&mut allowance, Event::Asking(large), secs(1)), Effect::Send);
}

#[test]
fn a_refusal_holds_every_request_back_twice_as_long_each_time_in_a_row() {
    let mut allowance = allowance();
    assert_eq!(ask(&mut allowance, 1, 0), Effect::Send);
    let throttled = |allowance: &mut Allowance, sent, now| {
        step(allowance, Event::Throttled { sent: secs(sent), asked: None }, secs(now));
    };
    throttled(&mut allowance, 0, 1);
    assert_eq!(ask(&mut allowance, 1, 1), Effect::Wait(secs(1)));
    assert_eq!(ask(&mut allowance, 1, 2), Effect::Send, "held a second");
    throttled(&mut allowance, 2, 3);
    assert_eq!(ask(&mut allowance, 1, 3), Effect::Wait(secs(2)), "the second in a row");
    throttled(&mut allowance, 5, 5);
    assert_eq!(ask(&mut allowance, 1, 5), Effect::Wait(secs(4)));
    for strike in 4..12 {
        throttled(&mut allowance, 100 * strike, 100 * strike);
    }
    assert_eq!(ask(&mut allowance, 1, 1_100), Effect::Wait(LONGEST_HOLD), "the longest");
}

#[test]
fn an_api_that_says_how_long_is_left_alone_as_long_and_none_waits_out_a_long_hold() {
    let mut allowance = allowance();
    step(&mut allowance, Event::Throttled { sent: secs(0), asked: Some(secs(40)) }, secs(1));
    assert_eq!(ask(&mut allowance, 1, 1), Effect::Wait(secs(40)));
    step(&mut allowance, Event::Throttled { sent: secs(41), asked: Some(secs(600)) }, secs(42));
    let gave_up = allowance.ask(1, Priority::Person);
    assert_eq!(step(&mut allowance, Event::Asking(gave_up), secs(43)), Effect::GiveUp);
    assert!(allowance.waiting.iter().all(|waiting| *waiting != gave_up), "it is in no one's way");
    assert_eq!(ask(&mut allowance, 1, 640), Effect::Wait(secs(2)), "nearly over, it is waited out");
    assert_eq!(ask(&mut allowance, 1, 642), Effect::Send);
}

#[test]
fn a_request_that_went_before_the_hold_began_doesnt_hold_it_longer_or_end_it() {
    let mut allowance = allowance();
    step(&mut allowance, Event::Throttled { sent: secs(0), asked: None }, secs(2));
    // Sent with the first, turned down after it: the hold has them in hand.
    step(&mut allowance, Event::Throttled { sent: secs(1), asked: None }, secs(2));
    step(&mut allowance, Event::Taken { sent: secs(1) }, secs(2));
    assert_eq!(ask(&mut allowance, 1, 2), Effect::Wait(secs(1)));
    assert_eq!(allowance.standing, Standing::Held { since: secs(2), until: secs(3), strikes: 1 });
}

#[test]
fn a_request_the_api_takes_once_held_clears_the_hold() {
    let mut allowance = allowance();
    step(&mut allowance, Event::Throttled { sent: secs(0), asked: None }, secs(0));
    step(&mut allowance, Event::Throttled { sent: secs(1), asked: None }, secs(1));
    step(&mut allowance, Event::Taken { sent: secs(3) }, secs(4));
    assert_eq!(allowance.standing, Standing::Clear);
    step(&mut allowance, Event::Throttled { sent: secs(5), asked: None }, secs(5));
    assert_eq!(ask(&mut allowance, 1, 5), Effect::Wait(secs(1)), "the first in a row again");
}

#[test]
fn a_quota_waits_out_what_its_allowance_says_on_the_thread_asking() {
    let stopwatch = Stopwatch::new();
    let quota = Quota::new(HUNDRED, stopwatch.clone());
    let first = quota.spend(70, Priority::Person).unwrap();
    stopwatch.pass(secs(10));
    let second = quota.spend(70, Priority::Person).unwrap();
    assert_eq!(stopwatch.waits(), [secs(50)]);
    assert_eq!(second, Sent(secs(60)));

    quota.throttled(second, None);
    quota.throttled(first, None);
    let third = quota.spend(1, Priority::Person).unwrap();
    assert_eq!(stopwatch.waits(), [secs(50), secs(1)], "one strike: the first went before the hold");
    quota.taken(third);
    quota.spend(1, Priority::Person).unwrap();
    assert_eq!(stopwatch.waits().len(), 2);

    // Every clone spends from the same allowance.
    quota.clone().spend(30, Priority::Person).unwrap();
    assert_eq!(stopwatch.waits().len(), 3);
}
