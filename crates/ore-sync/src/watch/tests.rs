use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;

use ore_net::stream::HangUp;

use super::Stop;

/// A hang-up that counts how often it is done.
fn counted() -> (HangUp, Arc<AtomicUsize>) {
    let count = Arc::new(AtomicUsize::new(0));
    let counting = count.clone();
    (HangUp::new(move || _ = counting.fetch_add(1, Ordering::SeqCst)), count)
}

#[test]
fn stopping_hangs_up_what_the_watch_waits_on_once() {
    let stop = Stop::new();
    let (hang_up, count) = counted();
    stop.hang_up_with(hang_up);
    assert!(!stop.is_stopped());
    assert_eq!(count.load(Ordering::SeqCst), 0);

    stop.clone().stop();
    assert!(stop.is_stopped(), "each clone stops the same watch");
    assert_eq!(count.load(Ordering::SeqCst), 1);
    stop.stop();
    assert_eq!(count.load(Ordering::SeqCst), 1, "stopped once");
}

#[test]
fn what_a_stopped_watch_comes_to_wait_on_is_hung_up_at_once() {
    let stop = Stop::new();
    stop.stop();
    let (hang_up, count) = counted();
    stop.hang_up_with(hang_up);
    assert_eq!(count.load(Ordering::SeqCst), 1);
}

#[test]
fn only_the_last_thing_waited_on_is_hung_up() {
    let stop = Stop::new();
    let (first, first_count) = counted();
    let (second, second_count) = counted();
    stop.hang_up_with(first);
    stop.hang_up_with(second);
    stop.stop();
    assert_eq!((first_count.load(Ordering::SeqCst), second_count.load(Ordering::SeqCst)), (0, 1));
}

#[test]
fn a_watch_never_waiting_stops_all_the_same() {
    let stop = Stop::new();
    stop.stop();
    assert!(stop.is_stopped());
}

#[test]
fn the_hang_up_runs_once_stopping_has_let_go_so_a_watch_may_look_meanwhile() {
    let stop = Stop::new();
    let looking = stop.clone();
    let (saw, seen) = mpsc::channel();
    stop.hang_up_with(HangUp::new(move || _ = saw.send(looking.is_stopped())));
    stop.stop();
    assert_eq!(seen.try_recv(), Ok(true));
}
