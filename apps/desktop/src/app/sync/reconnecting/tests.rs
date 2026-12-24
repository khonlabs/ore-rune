//! The computer waking and its network changing, with an account kept in step with a demo server.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, mpsc};

use jiff::SignedDuration;
use ore_core::sync::mail::State;
use ore_core::{Account, RemoteRef, ServerError};
use ore_sync::demo::DemoServer;
use ore_sync::{CalendarSession, Session, Transport, Watch};
use rune::{Env, NetworkKind, NetworkStatus, PowerEvent, Runtime};

use super::super::tests::{SYNCED, account, named, opened, server, state, synced, until, watcher};
use super::super::watching::Watcher;
use super::super::{Providers, Revoker, Servers};
use crate::App;
use crate::testing::settle;

fn offline() -> ServerError {
    ServerError::Unavailable("No connection.".to_owned())
}

/// The synced account, paused for want of a connection that is there again.
fn paused(server: &DemoServer) -> (Runtime<App>, Receiver<()>) {
    let (mut rt, woken) = synced(server);
    server.fail_with(Some(offline()));
    assert!(rt.update_if(|app, _| app.get_mail()));
    settle(&mut rt, &woken);
    assert!(matches!(state(&rt.state), State::Paused { failures: 1, .. }), "{:?}", state(&rt.state));
    server.fail_with(None);
    (rt, woken)
}

/// `app` in a window that hears of the system all that Ore's own does.
fn hearing(app: App) -> (Runtime<App>, Receiver<()>) {
    let env = Env { system_dark: false, scale: 2.0 };
    let mut rt = crate::hearing(rune::App::new(crate::spec()).init(move || app)).headless_runtime(crate::SIZE, env);
    let (wake, woken) = mpsc::channel();
    rt.state.setup(Arc::new(move || wake.send(()).unwrap_or(())));
    rt.frame(0.0);
    (rt, woken)
}

#[test]
fn a_network_that_comes_back_has_each_server_tried_again() {
    let server = server();
    let app = crate::testing::demo().syncing_with(Box::new(Providers::default().serving(SYNCED, &server)));
    let (mut rt, woken) = hearing(app);
    rt.update(|app, _| app.store.add_account(account(), Vec::new()).unwrap());
    settle(&mut rt, &woken);
    let calls = server.calls();

    rt.set_network_status(NetworkStatus::OFFLINE);
    settle(&mut rt, &woken);
    assert_eq!(server.calls(), calls, "no way to it: nothing to ask");
    rt.set_network_status(NetworkStatus::online_with(NetworkKind::Wifi));
    settle(&mut rt, &woken);
    assert!(server.calls() > calls, "a full pass");

    // Another network of the same kind.
    let calls = server.calls();
    rt.notify_network_path_change();
    settle(&mut rt, &woken);
    assert!(server.calls() > calls);
}

#[test]
fn a_pause_ends_as_the_way_opens_and_moments_after_the_last_try_at_the_soonest() {
    let server = server();
    let (mut rt, woken) = paused(&server);
    rt.update(|app, tx| app.power(PowerEvent::DidWake { user: true }, tx));
    let State::Paused { since, until, failures: 0, .. } = *state(&rt.state) else { panic!("{:?}", state(&rt.state)) };
    assert_eq!(until, since + SignedDuration::from_secs(5), "tried a moment ago");

    rt.update(|app, _| app.reconnect(until));
    settle(&mut rt, &woken);
    assert!(matches!(state(&rt.state), State::Resting { .. }), "{:?}", state(&rt.state));
}

/// The demo servers, counting the watches made of them.
struct Counting {
    servers: Providers,
    watches: Arc<AtomicUsize>,
}

impl Servers for Counting {
    fn session(&mut self, account: &Account) -> Option<Box<dyn Session>> {
        self.servers.session(account)
    }

    fn transport(&mut self, account: &Account) -> Option<Box<dyn Transport>> {
        self.servers.transport(account)
    }

    fn watch(&mut self, account: &Account) -> Option<Box<dyn Watch>> {
        self.watches.fetch_add(1, Ordering::SeqCst);
        self.servers.watch(account)
    }

    fn calendar(&mut self, account: &Account) -> Option<Box<dyn CalendarSession>> {
        self.servers.calendar(account)
    }

    fn revoker(&self, account: &Account) -> Option<Revoker> {
        self.servers.revoker(account)
    }
}

#[test]
fn a_watch_whose_connection_may_be_dead_is_let_go_and_another_starts_after_the_pass() {
    let server = server();
    let watches = Arc::new(AtomicUsize::new(0));
    let servers = Providers::default().serving(SYNCED, &server);
    let (mut rt, woken) = opened(Counting { servers, watches: watches.clone() });
    assert!(matches!(watcher(&rt.state), Watcher::On(_)));
    assert_eq!(watches.load(Ordering::SeqCst), 1);

    rt.update(|app, tx| app.power(PowerEvent::DidWake { user: true }, tx));
    assert!(matches!(watcher(&rt.state), Watcher::Off { .. }), "nothing says that it still hears");
    settle(&mut rt, &woken);
    assert!(matches!(watcher(&rt.state), Watcher::On(_)));
    assert_eq!(watches.load(Ordering::SeqCst), 2);

    server.delete(&RemoteRef::new("m1"));
    until(&mut rt, &woken, |app| named(app, "m1").is_none());
}
