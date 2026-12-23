use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use ore_core::{RemoteMailboxId, SyncScope};
use ore_net::FetchError;

use crate::graph::GraphAccount;
use crate::graph::testing::{Failure, Graph, account, at, message};
use crate::{Pace, Unwatched, Watch, WatchHandle};

/// Long enough for a watch asking every millisecond to have asked many times.
const QUIET: Duration = Duration::from_millis(50);
/// Longer than a watch asking every millisecond could take to tell of a change.
const PATIENCE: Duration = Duration::from_secs(10);

/// `account`'s watch, asking every `every`, on a thread of its own: what holds it, its news as it
/// hears it, and why it ends.
fn watching(account: &GraphAccount, every: Duration) -> (WatchHandle, Receiver<SyncScope>, JoinHandle<Unwatched>) {
    let mut watch = account.watch();
    let handle = WatchHandle::new(Pace::every(every));
    let held = handle.clone();
    let (tell, news) = mpsc::channel();
    let ended = thread::spawn(move || watch.watch(&held, &mut |scope| _ = tell.send(scope)));
    (handle, news, ended)
}

fn arrive(graph: &Arc<Graph>, folder: &str, subject: &str) -> String {
    graph.put(&message("ploy@example.com", subject, &format!("{subject}@example.com")), folder, at(1_796_600_000))
}

fn folder(id: &str) -> SyncScope {
    SyncScope::Mailbox(RemoteMailboxId::new(id))
}

/// Waits until the watch has asked about the counts of folder `id` in a request past the first
/// `before`: from then on, a change in that folder is news. Graph answers as it records a request.
fn counted(graph: &Arc<Graph>, id: &str, before: usize) {
    let path = format!("/me/mailFolders/{id}?");
    let asked =
        || graph.asked().iter().skip(before).any(|request| String::from_utf8_lossy(&request.body).contains(&path));
    let mut waits = PATIENCE.as_millis();
    while !asked() {
        assert!(waits > 0, "the watch never asked about {id}");
        waits -= 1;
        thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_folder_whose_mail_came_or_was_read_is_news_once() {
    let graph = Graph::new();
    let before = arrive(&graph, "f-inbox", "Before");
    let (handle, news, ended) = watching(&account(&graph), Duration::from_millis(1));
    counted(&graph, "f-inbox", 0);
    assert_eq!(news.recv_timeout(QUIET), Err(RecvTimeoutError::Timeout), "mail there already is no news");

    arrive(&graph, "f-inbox", "After");
    assert_eq!(news.recv_timeout(PATIENCE), Ok(folder("f-inbox")), "mail arriving");
    assert_eq!(news.recv_timeout(QUIET), Err(RecvTimeoutError::Timeout), "told of once");

    graph.set_read(&before, true);
    assert_eq!(news.recv_timeout(PATIENCE), Ok(folder("f-inbox")), "mail read elsewhere");
    graph.move_to(&before, "f-archive");
    let mut moved = [news.recv_timeout(PATIENCE).unwrap(), news.recv_timeout(PATIENCE).unwrap()];
    moved.sort_by_key(|scope| format!("{scope:?}"));
    assert_eq!(moved, [folder("f-archive"), folder("f-inbox")], "mail moved: both folders");

    handle.stop();
    assert_eq!(ended.join().unwrap(), Unwatched::Stopped);
}

#[test]
fn mail_in_folders_ore_doesnt_show_is_no_news() {
    let graph = Graph::new();
    let (handle, news, ended) = watching(&account(&graph), Duration::from_millis(1));
    counted(&graph, "f-inbox", 0);

    arrive(&graph, "f-outbox", "Going");
    assert_eq!(news.recv_timeout(QUIET), Err(RecvTimeoutError::Timeout));

    handle.stop();
    ended.join().unwrap();
}

#[test]
fn a_folder_gone_has_the_folders_listed_again() {
    let graph = Graph::new();
    graph.folder("f-paid", "Paid", "f-inbox");
    let (handle, news, ended) = watching(&account(&graph), Duration::from_millis(1));
    counted(&graph, "f-inbox", 0);

    graph.remove_folder("f-paid");
    graph.folder("f-trips", "Trips", "f-inbox");
    counted(&graph, "f-trips", 0);
    arrive(&graph, "f-trips", "Tickets");
    assert_eq!(news.recv_timeout(PATIENCE), Ok(folder("f-trips")), "a folder listed since is watched");

    handle.stop();
    ended.join().unwrap();
}

#[test]
fn a_watch_stopped_while_it_waits_ends_at_once() {
    let graph = Graph::new();
    let account = account(&graph);
    let (handle, _news, ended) = watching(&account, Duration::from_secs(3600));
    counted(&graph, "f-inbox", 0);
    handle.stop();
    assert_eq!(ended.join().unwrap(), Unwatched::Stopped);

    let asked = graph.asked().len();
    let handle = WatchHandle::new(Pace::EASY);
    handle.stop();
    let mut watch = account.watch();
    assert_eq!(watch.watch(&handle, &mut |_| panic!("no news")), Unwatched::Stopped, "stopped before it started");
    assert_eq!(graph.asked().len(), asked, "nothing asked");
}

#[test]
fn a_change_made_while_outlook_was_out_of_reach_is_news_once_it_is_back() {
    let graph = Graph::new();
    let (handle, news, ended) = watching(&account(&graph), Duration::from_millis(1));
    counted(&graph, "f-inbox", 0);
    graph.fail(Failure::cut_off(FetchError::Unreachable("no route to host".to_owned())));
    arrive(&graph, "f-inbox", "Meanwhile");
    assert_eq!(news.recv_timeout(QUIET), Err(RecvTimeoutError::Timeout));

    graph.heal();
    assert_eq!(news.recv_timeout(PATIENCE), Ok(folder("f-inbox")));

    handle.stop();
    assert_eq!(ended.join().unwrap(), Unwatched::Stopped);
}
