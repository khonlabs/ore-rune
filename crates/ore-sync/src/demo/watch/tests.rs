use std::sync::mpsc::{self, Receiver};
use std::thread::{self, JoinHandle};

use ore_core::{AccountId, Call, Change, Flags, RemoteMailboxId, ServerError, SyncScope, Work};

use crate::demo::DemoServer;
use crate::demo::tests::{header, reference, server};
use crate::{Pace, Session, Unwatched, Watch, WatchHandle};

/// A watch of `server` on a thread of its own: what stops it, its news as it hears it, and why it
/// ends.
fn watching(server: &DemoServer) -> (WatchHandle, Receiver<SyncScope>, JoinHandle<Unwatched>) {
    let mut watch = server.watch();
    let handle = WatchHandle::new(Pace::EASY);
    let held = handle.clone();
    let (tell, news) = mpsc::channel();
    let ended = thread::spawn(move || watch.watch(&held, &mut |scope| _ = tell.send(scope)));
    (handle, news, ended)
}

fn read() -> Change<RemoteMailboxId> {
    Change { set: Flags::SEEN, clear: Flags::empty(), refile: None }
}

fn out_of_reach() -> ServerError {
    ServerError::Unavailable("The server is down.".to_owned())
}

#[test]
fn each_change_made_elsewhere_is_news_of_the_account_until_the_watch_is_stopped() {
    let server = server();
    let (handle, news, ended) = watching(&server);

    server.put(header("m4", "INBOX", 4));
    assert_eq!(news.recv(), Ok(SyncScope::Account), "mail arriving");
    server.change(&reference("m1"), &read());
    assert_eq!(news.recv(), Ok(SyncScope::Account), "a message changed elsewhere");
    server.delete(&reference("m2"));
    assert_eq!(news.recv(), Ok(SyncScope::Account), "a message deleted elsewhere");

    handle.stop();
    assert_eq!(ended.join().unwrap(), Unwatched::Stopped);
    assert!(news.try_recv().is_err(), "nothing more");
}

#[test]
fn what_changed_before_the_watch_was_made_is_not_news() {
    let server = server();
    let mut watch = server.watch();
    server.fail_with(Some(out_of_reach()));

    let mut heard = Vec::new();
    let ended = watch.watch(&WatchHandle::new(Pace::EASY), &mut |scope| heard.push(scope));
    assert_eq!(heard, []);
    assert_eq!(ended, Unwatched::Failed(out_of_reach()), "a server failing already ends it at once");
}

#[test]
fn what_ore_asks_of_the_server_and_changes_that_change_nothing_are_not_news() {
    let server = server();
    let mut session = server.session();
    let mut watch = server.watch();
    server.put(header("m4", "INBOX", 4));

    let mut heard = Vec::new();
    let ended = watch.watch(&WatchHandle::new(Pace::EASY), &mut |scope| {
        heard.push(scope);
        if heard.len() == 1 {
            let call = Call {
                account: AccountId(1),
                work: Work::Change(read()),
                references: vec![reference("m1")],
                from: None,
                tries: 1,
            };
            session.perform(&call).renamed().unwrap();
            server.change(&reference("gone"), &read());
            server.delete(&reference("gone"));
            // What changed before the server failed is told first: nothing more did.
            server.fail_with(Some(out_of_reach()));
        }
    });
    assert_eq!(heard, [SyncScope::Account], "heard of m4 alone");
    assert_eq!(ended, Unwatched::Failed(out_of_reach()));
}

#[test]
fn a_watch_ends_once_the_server_starts_failing() {
    let server = server();
    let (_stop, news, ended) = watching(&server);

    server.fail_with(Some(out_of_reach()));
    assert_eq!(ended.join().unwrap(), Unwatched::Failed(out_of_reach()));
    assert!(news.try_recv().is_err());
}

#[test]
fn a_watch_stopped_before_it_waits_ends_at_once_telling_nothing() {
    let server = server();
    let mut watch = server.watch();
    server.put(header("m4", "INBOX", 4));
    let handle = WatchHandle::new(Pace::EASY);
    handle.stop();

    let mut heard = Vec::new();
    assert_eq!(watch.watch(&handle, &mut |scope| heard.push(scope)), Unwatched::Stopped);
    assert_eq!(heard, []);
    assert_eq!(server.session().mailboxes().map(|listed| listed.len()), Ok(4), "the server is let go of");
}

#[test]
fn a_silent_server_ends_each_watch_at_once_as_one_that_never_says() {
    let server = server().silent();
    let mut watch = server.watch();
    server.put(header("m4", "INBOX", 4));

    let mut heard = Vec::new();
    assert_eq!(watch.watch(&WatchHandle::new(Pace::EASY), &mut |scope| heard.push(scope)), Unwatched::Unsupported);
    assert_eq!(heard, []);
}
