use std::time::Duration;

use super::*;

#[test]
fn a_window_waiting_hears_what_woke_it_before_it_waited_and_gives_up_at_the_deadline() {
    let wake = Wake::default();
    let calls = wake.calls();
    wake.wake();
    assert!(wake.wait_past(calls, rune::time::now()), "woken between the look and the wait");
    assert!(!wake.wait_past(wake.calls(), rune::time::now() + Duration::from_millis(10)));
}

#[test]
fn a_window_waiting_is_woken_from_another_thread() {
    let wake = Wake::default();
    let calls = wake.calls();
    let worker = wake.clone();
    let working = std::thread::spawn(move || worker.wake());
    assert!(wake.wait_past(calls, rune::time::now() + Duration::from_secs(10)));
    working.join().unwrap();
}
