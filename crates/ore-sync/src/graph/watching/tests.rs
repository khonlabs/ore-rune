use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use ore_core::{RemoteMailboxId, SyncScope};
use ore_net::{FetchError, Request};

use crate::graph::GraphAccount;
use crate::graph::testing::{Failure, Graph, account, at, message};
use crate::{Pace, Session, Unwatched, Watch, WatchHandle};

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

/// Waits until the watch has asked all of a question past the first `before` requests: from then on, a
/// change is news. Graph answers as it records a request.
fn asked(graph: &Arc<Graph>, before: usize) {
    let latest = |request: &Request| request.url.contains("lastModifiedDateTime");
    let mut waits = PATIENCE.as_millis();
    while !graph.asked().iter().skip(before).any(latest) {
        assert!(waits > 0, "the watch never asked");
        waits -= 1;
        thread::sleep(Duration::from_millis(1));
    }
}

/// The folders told of from now until nothing more is, each with how often.
fn told(news: &Receiver<SyncScope>) -> BTreeMap<SyncScope, usize> {
    let mut told = BTreeMap::new();
    let mut patience = PATIENCE;
    while let Ok(scope) = news.recv_timeout(patience) {
        *told.entry(scope).or_default() += 1;
        patience = QUIET;
    }
    told
}

/// Exchange may count a message before the changes of its folder name it: read once more, they do.
#[test]
fn a_folder_whose_mail_came_or_was_read_is_news_then_and_at_the_next_question() {
    let graph = Graph::new();
    let before = arrive(&graph, "f-inbox", "Before");
    let account = account(&graph);
    // As the account's first pass does.
    account.session().mailboxes().unwrap();
    let mut watch = account.watch();
    assert_eq!(watch.look(), Ok(vec![]), "mail there already is no news");
    let mut told = |folders: &[&str], what: &str| {
        let folders: Vec<SyncScope> = folders.iter().map(|id| folder(id)).collect();
        for question in ["now", "once more", "no more"] {
            let news = if question == "no more" { Vec::new() } else { folders.clone() };
            assert_eq!(watch.look(), Ok(news), "{what}: {question}");
        }
    };

    arrive(&graph, "f-inbox", "After");
    told(&["f-inbox"], "mail arriving");
    graph.set_read(&before, true);
    told(&["f-inbox"], "mail read elsewhere");
    graph.set_flagged(&before, true);
    told(&["f-inbox"], "mail flagged elsewhere, which no count says");
    graph.move_to(&before, "f-archive");
    told(&["f-archive", "f-inbox"], "mail moved: both folders");
}

/// The account's first pass lists its folders, and reads them for a while; the watch starts meanwhile.
#[test]
fn what_changed_since_the_folders_were_listed_is_news_as_the_watch_starts() {
    let graph = Graph::new();
    let account = account(&graph);
    account.session().mailboxes().unwrap();
    arrive(&graph, "f-inbox", "Meanwhile");

    let (handle, news, ended) = watching(&account, Duration::from_secs(3600));
    assert_eq!(news.recv_timeout(PATIENCE), Ok(folder("f-inbox")));

    handle.stop();
    ended.join().unwrap();
}

#[test]
fn mail_in_folders_ore_doesnt_show_is_no_news() {
    let graph = Graph::new();
    let (handle, news, ended) = watching(&account(&graph), Duration::from_millis(1));
    asked(&graph, 0);

    let going = arrive(&graph, "f-outbox", "Going");
    graph.set_flagged(&going, true);
    assert_eq!(news.recv_timeout(QUIET), Err(RecvTimeoutError::Timeout));

    handle.stop();
    ended.join().unwrap();
}

/// Reading it, the account's syncing finds that it isn't among the mailboxes, and lists them again.
#[test]
fn a_folder_made_since_is_news_and_one_gone_silences_no_other() {
    let graph = Graph::new();
    graph.folder("f-paid", "Paid", "f-inbox");
    let (handle, news, ended) = watching(&account(&graph), Duration::from_millis(1));
    asked(&graph, 0);

    graph.remove_folder("f-paid");
    graph.folder("f-trips", "Trips", "f-inbox");
    assert!(told(&news).contains_key(&folder("f-trips")));
    arrive(&graph, "f-trips", "Tickets");
    assert!(told(&news).contains_key(&folder("f-trips")));

    handle.stop();
    ended.join().unwrap();
}

/// The latest changes are more than an account needs to be watched.
#[test]
fn an_account_that_wont_list_its_latest_changes_is_watched_by_its_counts() {
    let graph = Graph::new();
    graph.fail(Failure::refusing(400, "InefficientFilter").at("lastModifiedDateTime"));
    let (handle, news, ended) = watching(&account(&graph), Duration::from_millis(1));
    asked(&graph, 0);

    arrive(&graph, "f-inbox", "After");
    assert_eq!(news.recv_timeout(PATIENCE), Ok(folder("f-inbox")));

    handle.stop();
    assert_eq!(ended.join().unwrap(), Unwatched::Stopped);
}

/// However many folders it has: Outlook lets an account ask only so much.
#[test]
fn a_question_is_one_request_for_the_counts_and_one_for_the_latest_changes() {
    let graph = Graph::new();
    for n in 0..60 {
        graph.folder(&format!("f-{n}"), &format!("Project {n}"), "f-msgfolderroot");
    }
    let account = account(&graph);
    account.session().mailboxes().unwrap();
    let before = graph.asked().len();

    let mut watch = account.watch();
    watch.look().unwrap();

    assert_eq!(graph.asked().len(), before + 2);
}

#[test]
fn a_watch_stopped_while_it_waits_ends_at_once() {
    let graph = Graph::new();
    let account = account(&graph);
    let (handle, _news, ended) = watching(&account, Duration::from_secs(3600));
    asked(&graph, 0);
    handle.stop();
    assert_eq!(ended.join().unwrap(), Unwatched::Stopped);

    let before = graph.asked().len();
    let handle = WatchHandle::new(Pace::EASY);
    handle.stop();
    let mut watch = account.watch();
    assert_eq!(watch.watch(&handle, &mut |_| panic!("no news")), Unwatched::Stopped, "stopped before it started");
    assert_eq!(graph.asked().len(), before, "nothing asked");
}

#[test]
fn a_change_made_while_outlook_was_out_of_reach_is_news_once_it_is_back() {
    let graph = Graph::new();
    let (handle, news, ended) = watching(&account(&graph), Duration::from_millis(1));
    asked(&graph, 0);
    graph.fail(Failure::cut_off(FetchError::Unreachable("no route to host".to_owned())));
    arrive(&graph, "f-inbox", "Meanwhile");
    assert_eq!(news.recv_timeout(QUIET), Err(RecvTimeoutError::Timeout));

    graph.heal();
    assert_eq!(news.recv_timeout(PATIENCE), Ok(folder("f-inbox")));

    handle.stop();
    assert_eq!(ended.join().unwrap(), Unwatched::Stopped);
}
