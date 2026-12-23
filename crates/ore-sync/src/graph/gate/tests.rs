use std::sync::mpsc;
use std::thread;

use super::*;
use crate::quota::testing::Stopwatch;

const fn secs(seconds: u64) -> Duration {
    Duration::from_secs(seconds)
}

/// A request that takes `places`, asking to go at `now` for the first time.
fn ask(turns: &mut Turns, places: usize, priority: Priority, now: u64) -> (Ask, Effect) {
    let ask = turns.ask(places, priority);
    (ask, step(turns, Event::Asking(ask), secs(now)))
}

#[test]
fn as_many_requests_go_at_once_as_outlook_runs() {
    let mut turns = Turns::new();
    for _ in 0..PLACES {
        assert_eq!(ask(&mut turns, 1, Priority::Person, 0).1, Effect::Go(1));
    }
    let (fifth, effect) = ask(&mut turns, 1, Priority::Person, 0);
    assert_eq!(effect, Effect::Queue);
    step(&mut turns, Event::Left(1), secs(1));
    assert_eq!(step(&mut turns, Event::Asking(fifth), secs(1)), Effect::Go(1));
}

#[test]
fn a_batch_takes_every_place_free_and_doesnt_wait_for_the_rest() {
    let mut turns = Turns::new();
    ask(&mut turns, 1, Priority::Person, 0);
    assert_eq!(ask(&mut turns, 20, Priority::Person, 0).1, Effect::Go(3), "a long answer keeps the other");
    assert_eq!(ask(&mut turns, 1, Priority::Person, 0).1, Effect::Queue);
}

#[test]
fn the_persons_requests_go_first_then_in_the_order_they_were_asked() {
    let mut turns = Turns::new();
    ask(&mut turns, 4, Priority::Person, 0);
    let (background, _) = ask(&mut turns, 1, Priority::Background, 0);
    let (first, _) = ask(&mut turns, 4, Priority::Person, 0);
    let (second, _) = ask(&mut turns, 1, Priority::Person, 0);
    step(&mut turns, Event::Left(4), secs(1));
    assert_eq!(step(&mut turns, Event::Asking(background), secs(1)), Effect::Queue);
    assert_eq!(step(&mut turns, Event::Asking(second), secs(1)), Effect::Queue);
    assert_eq!(step(&mut turns, Event::Asking(first), secs(1)), Effect::Go(4));
    step(&mut turns, Event::Left(4), secs(2));
    assert_eq!(step(&mut turns, Event::Asking(second), secs(2)), Effect::Go(1));
    assert_eq!(step(&mut turns, Event::Asking(background), secs(2)), Effect::Go(1));
}

#[test]
fn outlook_asking_to_be_left_alone_shuts_the_gate_for_all() {
    let mut turns = Turns::new();
    ask(&mut turns, 1, Priority::Person, 0);
    step(&mut turns, Event::Throttled { sent: secs(0), asked: Some(secs(9)) }, secs(1));
    let (waiting, effect) = ask(&mut turns, 1, Priority::Person, 2);
    assert_eq!(effect, Effect::Wait(secs(8)));
    assert_eq!(step(&mut turns, Event::Asking(waiting), secs(10)), Effect::Go(1));
    step(&mut turns, Event::Throttled { sent: secs(10), asked: Some(secs(300)) }, secs(11));
    let (_, effect) = ask(&mut turns, 1, Priority::Person, 12);
    assert_eq!(effect, Effect::GiveUp, "longer than anyone waits");
    assert_eq!(turns.waiting, [], "and it holds no one up");
    assert_eq!(ask(&mut turns, 1, Priority::Person, 311).1, Effect::Go(1));
}

#[test]
fn a_request_waits_for_one_under_way_to_leave() {
    let gate = Gate::new(Stopwatch::new());
    let whole = gate.enter(PLACES, Priority::Person).unwrap();
    let (went, goes) = mpsc::channel();
    thread::scope(|scope| {
        scope.spawn(|| {
            let place = gate.enter(1, Priority::Person).unwrap();
            went.send(()).unwrap();
            drop(place);
        });
        assert!(goes.recv_timeout(Duration::from_millis(50)).is_err(), "no place is free");
        drop(whole);
        goes.recv_timeout(secs(10)).expect("it goes once there is one");
    });
}

#[test]
fn a_hold_is_waited_out_on_the_thread_that_asks_and_a_long_one_is_told_of() {
    let stopwatch = Stopwatch::new();
    let gate = Gate::new(stopwatch.clone());
    let sent = gate.enter(1, Priority::Person).unwrap().sent();
    gate.throttled(sent, Some(secs(3)));
    let sent = gate.enter(1, Priority::Person).unwrap().sent();
    assert_eq!(stopwatch.waits(), [secs(3)]);
    gate.taken(sent);
    gate.throttled(sent, Some(secs(600)));
    assert!(matches!(gate.enter(1, Priority::Person), Err(ServerError::RateLimited(_))));
    assert_eq!(stopwatch.waits().len(), 1);
}
