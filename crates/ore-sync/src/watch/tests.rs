use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use ore_core::{ServerError, SyncScope};
use ore_net::stream::HangUp;

use super::{Pace, Unwatched, WatchHandle, ask_on};

/// Longer than a watch wanted at once could take to ask.
const PATIENCE: Duration = Duration::from_secs(10);
/// Long enough for a watch wanted at once to have asked.
const QUIET: Duration = Duration::from_millis(50);
/// A pace at which no test sees a second question.
const RARELY: Pace = Pace::every(Duration::from_secs(3600));

/// A hang-up that counts how often it is done.
fn counted() -> (HangUp, Arc<AtomicUsize>) {
    let count = Arc::new(AtomicUsize::new(0));
    let counting = count.clone();
    (HangUp::new(move || _ = counting.fetch_add(1, Ordering::SeqCst)), count)
}

#[test]
fn stopping_hangs_up_what_the_watch_waits_on_once() {
    let handle = WatchHandle::new(Pace::EASY);
    let (hang_up, count) = counted();
    handle.hang_up_with(hang_up);
    assert!(!handle.is_stopped());
    assert_eq!(count.load(Ordering::SeqCst), 0);

    handle.clone().stop();
    assert!(handle.is_stopped(), "each clone stops the same watch");
    assert_eq!(count.load(Ordering::SeqCst), 1);
    handle.stop();
    assert_eq!(count.load(Ordering::SeqCst), 1, "stopped once");
}

#[test]
fn what_a_stopped_watch_comes_to_wait_on_is_hung_up_at_once() {
    let handle = WatchHandle::new(Pace::EASY);
    handle.stop();
    let (hang_up, count) = counted();
    handle.hang_up_with(hang_up);
    assert_eq!(count.load(Ordering::SeqCst), 1);
}

#[test]
fn only_the_last_thing_waited_on_is_hung_up() {
    let handle = WatchHandle::new(Pace::EASY);
    let (first, first_count) = counted();
    let (second, second_count) = counted();
    handle.hang_up_with(first);
    handle.hang_up_with(second);
    handle.stop();
    assert_eq!((first_count.load(Ordering::SeqCst), second_count.load(Ordering::SeqCst)), (0, 1));
}

#[test]
fn a_watch_never_waiting_stops_all_the_same() {
    let handle = WatchHandle::new(Pace::EASY);
    handle.stop();
    assert!(handle.is_stopped());
}

#[test]
fn the_hang_up_runs_once_stopping_has_let_go_so_a_watch_may_look_meanwhile() {
    let handle = WatchHandle::new(Pace::EASY);
    let looking = handle.clone();
    let (saw, seen) = mpsc::channel();
    handle.hang_up_with(HangUp::new(move || _ = saw.send(looking.is_stopped())));
    handle.stop();
    assert_eq!(seen.try_recv(), Ok(true));
}

#[test]
fn a_watch_that_asks_goes_on_asking_over_one_connection() {
    assert!(Pace::CLOSE.wait() < ore_net::KEPT && Pace::EASY.wait() < ore_net::KEPT);
}

#[test]
fn a_watch_that_asks_does_so_at_once_when_the_person_comes_back_and_not_as_they_leave() {
    let handle = WatchHandle::new(RARELY);
    let held = handle.clone();
    let (ask, asked) = mpsc::channel();
    let ended = thread::spawn(move || {
        ask_on(&held, &mut |_| {}, || {
            ask.send(()).unwrap();
            Ok(Vec::new())
        })
    });
    assert!(asked.recv_timeout(QUIET).is_err(), "nothing is asked until it has waited");

    handle.set_pace(Pace::every(Duration::from_secs(1800)));
    asked.recv_timeout(PATIENCE).expect("a closer pace asks at once");
    handle.set_pace(RARELY);
    assert!(asked.recv_timeout(QUIET).is_err());

    handle.stop();
    assert_eq!(ended.join().unwrap(), Unwatched::Stopped);
}

#[test]
fn a_watch_waited_on_otherwise_asks_in_its_turn_or_once_it_is_wanted() {
    let handle = WatchHandle::new(Pace::EASY);
    let (Pace(easy), Pace(close)) = (Pace::EASY, Pace::CLOSE);
    let waited = Duration::from_secs(5);
    assert_eq!(handle.left(waited), Some(easy - waited));
    assert_eq!(handle.left(easy), None, "its turn has come");

    handle.hang_up_with(counted().0);
    handle.set_pace(Pace::CLOSE);
    assert_eq!(handle.left(waited), None, "a closer pace has it ask at once, whatever it waits on");
    assert!(handle.ask());
    assert_eq!(handle.left(waited), Some(close - waited), "asked, it waits for its turn again");
    handle.set_pace(Pace::EASY);
    assert_eq!(handle.left(waited), Some(easy - waited), "and longer, once the person leaves");

    handle.stop();
    assert_eq!(handle.left(Duration::ZERO), None);
    assert!(!handle.ask(), "stopped, it asks nothing more");
}

#[test]
fn a_question_that_doesnt_get_through_is_asked_again_and_one_turned_away_ends_the_watch() {
    let mut answers = vec![
        Ok(vec![SyncScope::Account]),
        Err(ServerError::Unavailable("No connection.".to_owned())),
        Ok(vec![SyncScope::Account]),
        Err(ServerError::NoCredentials),
    ]
    .into_iter();
    let mut news = 0;
    let handle = WatchHandle::new(Pace::every(Duration::ZERO));
    let ended = ask_on(&handle, &mut |_| news += 1, || answers.next().unwrap());
    assert_eq!((news, ended), (2, Unwatched::Failed(ServerError::NoCredentials)));
}

#[test]
fn wanting_a_watch_its_server_tells_unasked_leaves_it_waiting() {
    let handle = WatchHandle::new(Pace::EASY);
    let (hang_up, count) = counted();
    handle.hang_up_with(hang_up);
    handle.set_pace(Pace::CLOSE);
    handle.stop();
    assert_eq!(count.load(Ordering::SeqCst), 1, "still hung up once stopped");
}
