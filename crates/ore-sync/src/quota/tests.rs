use super::testing::Stopwatch;
use super::*;

fn at(second: i64) -> Timestamp {
    Timestamp::from_second(1_800_000_000 + second).unwrap()
}

fn secs(secs: i64) -> SignedDuration {
    SignedDuration::from_secs(secs)
}

/// A budget of 100 units a minute.
fn allowance() -> Allowance {
    Allowance::new(Budget { units: 100, window: SignedDuration::from_mins(1) })
}

#[test]
fn ore_spends_nine_tenths_of_a_quota_a_minute() {
    assert_eq!(Budget::under(6_000), Budget { units: 5_400, window: SignedDuration::from_mins(1) });
    assert_eq!(Budget::under(600).units, 540);
}

#[test]
fn requests_go_while_the_minute_just_gone_has_room_for_them() {
    let mut allowance = allowance();
    assert_eq!(step(&mut allowance, Event::Asking(60), at(0)), Effect::Send);
    assert_eq!(step(&mut allowance, Event::Asking(40), at(10)), Effect::Send, "the budget, all of it");
    assert_eq!(step(&mut allowance, Event::Asking(1), at(20)), Effect::Wait(secs(40)), "until the first leaves");
    assert_eq!(step(&mut allowance, Event::Asking(50), at(59)), Effect::Wait(secs(1)));
    assert_eq!(step(&mut allowance, Event::Asking(50), at(60)), Effect::Send, "60 units left the window");
    assert_eq!(
        step(&mut allowance, Event::Asking(80), at(61)),
        Effect::Wait(secs(59)),
        "room for 80 only once the 40 has left too: 90 units are in the window until then"
    );
}

#[test]
fn a_request_dearer_than_the_whole_budget_goes_once_the_window_is_empty() {
    let mut allowance = allowance();
    assert_eq!(step(&mut allowance, Event::Asking(10), at(0)), Effect::Send);
    assert_eq!(step(&mut allowance, Event::Asking(500), at(1)), Effect::Wait(secs(59)));
    assert_eq!(step(&mut allowance, Event::Asking(500), at(60)), Effect::Send);
    assert_eq!(step(&mut allowance, Event::Asking(1), at(61)), Effect::Wait(secs(59)), "it spent the budget");
}

#[test]
fn a_refusal_holds_every_request_back_twice_as_long_each_time_in_a_row() {
    let mut allowance = allowance();
    assert_eq!(step(&mut allowance, Event::Asking(1), at(0)), Effect::Send);
    step(&mut allowance, Event::Throttled { sent: at(0) }, at(1));
    assert_eq!(step(&mut allowance, Event::Asking(1), at(1)), Effect::Wait(secs(1)));
    assert_eq!(step(&mut allowance, Event::Asking(1), at(2)), Effect::Send, "held a second");
    step(&mut allowance, Event::Throttled { sent: at(2) }, at(3));
    assert_eq!(step(&mut allowance, Event::Asking(1), at(3)), Effect::Wait(secs(2)), "the second in a row");
    step(&mut allowance, Event::Throttled { sent: at(5) }, at(5));
    assert_eq!(step(&mut allowance, Event::Asking(1), at(5)), Effect::Wait(secs(4)));
    for strike in 4..12 {
        step(&mut allowance, Event::Throttled { sent: at(100 * strike) }, at(100 * strike));
    }
    assert_eq!(step(&mut allowance, Event::Asking(1), at(1_100)), Effect::Wait(LONGEST_HOLD), "the longest");
}

#[test]
fn a_request_that_went_before_the_hold_began_doesnt_hold_it_longer_or_end_it() {
    let mut allowance = allowance();
    step(&mut allowance, Event::Throttled { sent: at(0) }, at(2));
    // Sent with the first, turned down after it: the hold has them in hand.
    step(&mut allowance, Event::Throttled { sent: at(1) }, at(2));
    step(&mut allowance, Event::Taken { sent: at(1) }, at(2));
    assert_eq!(step(&mut allowance, Event::Asking(1), at(2)), Effect::Wait(secs(1)));
    assert_eq!(allowance.standing, Standing::Held { since: at(2), until: at(3), strikes: 1 });
}

#[test]
fn a_request_the_api_takes_once_held_clears_the_hold() {
    let mut allowance = allowance();
    step(&mut allowance, Event::Throttled { sent: at(0) }, at(0));
    step(&mut allowance, Event::Throttled { sent: at(1) }, at(1));
    step(&mut allowance, Event::Taken { sent: at(3) }, at(4));
    assert_eq!(allowance.standing, Standing::Clear);
    step(&mut allowance, Event::Throttled { sent: at(5) }, at(5));
    assert_eq!(step(&mut allowance, Event::Asking(1), at(5)), Effect::Wait(secs(1)), "the first in a row again");
}

#[test]
fn copies_of_ore_turned_down_together_ask_again_apart() {
    let now = at(0) + SignedDuration::from_millis(250);
    assert_eq!(hold(1, now), SignedDuration::from_millis(1_250));
    assert_eq!(hold(3, now), SignedDuration::from_millis(4_250));
}

#[test]
fn a_quota_waits_out_what_its_allowance_says_on_the_thread_asking() {
    let stopwatch = Stopwatch::new();
    let quota = Quota::new(Budget { units: 100, window: SignedDuration::from_mins(1) }, stopwatch.clone());
    let first = quota.spend(70);
    stopwatch.pass(secs(10));
    let second = quota.spend(70);
    assert_eq!(stopwatch.waits(), [secs(50)]);
    assert_eq!(second, Sent(at(60)));

    quota.throttled(second);
    quota.throttled(first);
    let third = quota.spend(1);
    assert_eq!(stopwatch.waits(), [secs(50), secs(1)], "one strike: the first went before the hold");
    quota.taken(third);
    quota.spend(1);
    assert_eq!(stopwatch.waits().len(), 2);

    // Every clone spends from the same allowance.
    quota.clone().spend(30);
    assert_eq!(stopwatch.waits().len(), 3);
}
