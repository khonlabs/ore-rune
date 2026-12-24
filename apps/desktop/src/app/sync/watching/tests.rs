use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use ore_core::sync::mail::{Event, State};
use ore_core::sync::{Last, Order, step};
use ore_core::{RemoteMailboxId, ServerError, SyncScope, Timestamp};
use ore_net::stream::HangUp;
use ore_sync::{Pace, Unwatched, Watch, WatchHandle};

use super::Watcher;
use crate::app::wake::Wake;

const WAIT: Duration = Duration::from_secs(10);

fn at(seconds: i64) -> Timestamp {
    Timestamp::from_second(1_796_428_800 + seconds).unwrap()
}

/// An account resting after a full pass that reached its server, ending at `seconds`.
fn rested(seconds: i64) -> State {
    State::Resting { next: at(seconds + 300), last: Last::Synced { at: at(seconds), skipped: Vec::new() } }
}

/// An account in a full pass.
fn checking() -> State {
    let mut state = State::new(at(0));
    step(&mut state, Event::Tick, at(0));
    state
}

fn paused() -> State {
    State::Paused {
        since: at(570),
        until: at(600),
        error: ServerError::Unavailable("No connection.".to_owned()),
        failures: 1,
        order: Order::HandOverFirst,
        failing: Vec::new(),
    }
}

fn inbox() -> SyncScope {
    SyncScope::Mailbox(RemoteMailboxId::new("INBOX"))
}

/// A wake, and where each time it wakes the window shows.
fn waking() -> (Wake, Receiver<()>) {
    let wake = Wake::default();
    let (woke, woken) = mpsc::channel();
    wake.set(Arc::new(move || _ = woke.send(())));
    (wake, woken)
}

/// A watch that tells of `news`, then ends as `ending` says or, with none, waits to be stopped.
struct Scripted {
    news: Vec<SyncScope>,
    ending: Option<Unwatched>,
    /// Told once a watch waiting to be stopped was.
    stopped: Option<Sender<()>>,
}

impl Watch for Scripted {
    fn watch(&mut self, handle: &WatchHandle, news: &mut dyn FnMut(SyncScope)) -> Unwatched {
        for scope in self.news.drain(..) {
            news(scope);
        }
        if let Some(ending) = self.ending.take() {
            return ending;
        }
        let (hung_up, hanging) = mpsc::channel();
        handle.hang_up_with(HangUp::new(move || _ = hung_up.send(())));
        hanging.recv().unwrap();
        if let Some(stopped) = &self.stopped {
            stopped.send(()).unwrap();
        }
        Unwatched::Stopped
    }
}

/// A watch telling of `news`, then ending as `ending` says.
fn ending(news: Vec<SyncScope>, ending: Unwatched) -> impl FnOnce() -> Option<Box<dyn Watch>> {
    move || Some(Box::new(Scripted { news, ending: Some(ending), stopped: None }) as Box<dyn Watch>)
}

/// A watch telling of `news`, then waiting until it is stopped, which `stopped` is told.
fn waiting(news: Vec<SyncScope>, stopped: &Sender<()>) -> impl FnOnce() -> Option<Box<dyn Watch>> {
    let stopped = Some(stopped.clone());
    move || Some(Box::new(Scripted { news, ending: None, stopped }) as Box<dyn Watch>)
}

/// What starts no watch, there being none to start.
fn unwanted() -> Option<Box<dyn Watch>> {
    panic!("no watch starts now")
}

/// What `watcher` hears until its watch has told `count` things, ended or not.
fn hear(watcher: &mut Watcher, state: &State, woken: &Receiver<()>, count: usize) -> Vec<SyncScope> {
    let mut news = Vec::new();
    for _ in 0..count {
        woken.recv_timeout(WAIT).expect("the watch wakes the window each time it tells something");
        news.extend(watcher.take_news(state));
    }
    news
}

#[test]
fn a_server_is_watched_once_a_full_pass_has_reached_it_and_told_news_is_taken() {
    let (wake, woken) = waking();
    let (stopped, was_stopped) = mpsc::channel();
    let mut watcher = Watcher::new();
    watcher.follow(&State::new(at(0)), unwanted, Pace::EASY, &wake);
    assert!(matches!(watcher, Watcher::Off { after: None }), "not before a pass");

    watcher.follow(&rested(10), waiting(vec![inbox(), SyncScope::Account], &stopped), Pace::EASY, &wake);
    assert!(matches!(watcher, Watcher::On(_)));
    assert_eq!(hear(&mut watcher, &rested(10), &woken, 2), [inbox(), SyncScope::Account]);
    assert!(matches!(watcher, Watcher::On(_)), "still watching");
    watcher.follow(&rested(20), unwanted, Pace::EASY, &wake);

    drop(watcher);
    was_stopped.recv_timeout(WAIT).expect("a watcher let go of stops its watch");
}

#[test]
fn a_server_ore_cant_watch_or_that_never_says_is_never_watched() {
    let (wake, woken) = waking();
    let mut unwatchable = Watcher::new();
    unwatchable.follow(&rested(10), || None, Pace::EASY, &wake);
    assert!(matches!(unwatchable, Watcher::Never));
    unwatchable.follow(&rested(20), unwanted, Pace::EASY, &wake);

    let mut silent = Watcher::new();
    silent.follow(&rested(10), ending(Vec::new(), Unwatched::Unsupported), Pace::EASY, &wake);
    assert_eq!(hear(&mut silent, &rested(10), &woken, 1), []);
    assert!(matches!(silent, Watcher::Never));
    silent.follow(&rested(20), unwanted, Pace::EASY, &wake);
    assert!(matches!(silent, Watcher::Never));
}

#[test]
fn a_watch_that_fails_starts_again_once_the_next_full_pass_has_reached_the_server() {
    let (wake, woken) = waking();
    let (stopped, _) = mpsc::channel();
    let mut watcher = Watcher::new();
    let failed = Unwatched::Failed(ServerError::Unavailable("The connection broke.".to_owned()));
    watcher.follow(&rested(10), ending(vec![inbox()], failed), Pace::EASY, &wake);
    assert_eq!(hear(&mut watcher, &rested(10), &woken, 2), [inbox()], "what it told before it failed counts");

    assert!(matches!(watcher, Watcher::Off { after: Some(after) } if after == at(10)));
    watcher.follow(&rested(10), unwanted, Pace::EASY, &wake);
    watcher.follow(&checking(), unwanted, Pace::EASY, &wake);
    watcher.follow(&rested(20), waiting(Vec::new(), &stopped), Pace::EASY, &wake);
    assert!(matches!(watcher, Watcher::On(_)), "watched again");

    // The clock was set back between two passes.
    watcher.let_go(&rested(3600));
    watcher.follow(&rested(3600), unwanted, Pace::EASY, &wake);
    watcher.follow(&rested(30), waiting(Vec::new(), &stopped), Pace::EASY, &wake);
    assert!(matches!(watcher, Watcher::On(_)), "a later pass, whatever the clock says");
}

#[test]
fn an_account_paused_or_signed_out_is_not_watched_until_a_full_pass_reaches_its_server_again() {
    let (wake, _woken) = waking();
    let (stopped, was_stopped) = mpsc::channel();
    let mut watcher = Watcher::new();
    watcher.follow(&rested(10), waiting(Vec::new(), &stopped), Pace::EASY, &wake);

    watcher.follow(&paused(), unwanted, Pace::EASY, &wake);
    assert!(matches!(watcher, Watcher::Off { after: None }));
    was_stopped.recv_timeout(WAIT).expect("its watch is stopped");
    watcher.follow(&paused(), unwanted, Pace::EASY, &wake);

    watcher.follow(&rested(20), waiting(Vec::new(), &stopped), Pace::EASY, &wake);
    assert!(matches!(watcher, Watcher::On(_)), "watched again once a pass reached the server");
    watcher.follow(&State::SignedOut, unwanted, Pace::EASY, &wake);
    assert!(matches!(watcher, Watcher::Off { after: None }));
    was_stopped.recv_timeout(WAIT).expect("its watch is stopped");
}

#[test]
fn a_watch_that_panics_is_off_until_the_next_full_pass() {
    struct Panics;
    impl Watch for Panics {
        fn watch(&mut self, _: &WatchHandle, _: &mut dyn FnMut(SyncScope)) -> Unwatched {
            panic!("a bug in the watch")
        }
    }
    let (wake, woken) = waking();
    let mut watcher = Watcher::new();
    watcher.follow(&rested(10), || Some(Box::new(Panics) as Box<dyn Watch>), Pace::EASY, &wake);
    let mut news = Vec::new();
    while matches!(watcher, Watcher::On(_)) {
        woken.recv_timeout(WAIT).expect("its thread wakes the window as it goes, however it goes");
        news.extend(watcher.take_news(&rested(10)));
    }
    assert_eq!(news, []);
    assert!(matches!(watcher, Watcher::Off { after: Some(after) } if after == at(10)));
}
