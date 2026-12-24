use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use ore_core::{ChangeSet, ServerError, SyncScope, SyncState, Timestamp};
use ore_net::FetchError;

use crate::gmail::GmailAccount;
use crate::gmail::testing::{self, Gmail, message};
use crate::{Pace, Session, Unwatched, Watch, WatchHandle};

/// Long enough for a watch asking every millisecond to have asked many times.
const QUIET: Duration = Duration::from_millis(50);
/// Longer than a watch asking every millisecond could take to tell of a change.
const PATIENCE: Duration = Duration::from_secs(10);

/// `account`'s watch, asking every `every`, on a thread of its own: what holds it, its news as it
/// hears it, and why it ends.
fn watching(account: &GmailAccount, every: Duration) -> (WatchHandle, Receiver<SyncScope>, JoinHandle<Unwatched>) {
    let mut watch = account.watch();
    let handle = WatchHandle::new(Pace::every(every));
    let held = handle.clone();
    let (tell, news) = mpsc::channel();
    let ended = thread::spawn(move || watch.watch(&held, &mut |scope| _ = tell.send(scope)));
    (handle, news, ended)
}

fn arrive(gmail: &Arc<Gmail>, subject: &str) {
    let source = message("ploy@example.com", subject, &format!("{subject}@example.com"));
    gmail.put(&source, &["INBOX"], Timestamp::from_second(1_796_600_000).unwrap());
}

/// Reads the account through a session of `account`'s, as its worker does.
fn read(account: &GmailAccount) {
    account.session().sync(&SyncScope::Account, &SyncState::default()).unwrap();
}

#[test]
fn a_change_past_what_the_sessions_read_is_news_of_the_account_once() {
    let gmail = Gmail::new();
    arrive(&gmail, "Before");
    let account = testing::account(&gmail);
    read(&account);
    let (handle, news, ended) = watching(&account, Duration::from_millis(1));
    assert_eq!(news.recv_timeout(QUIET), Err(RecvTimeoutError::Timeout), "what was read is no news");

    arrive(&gmail, "After");
    assert_eq!(news.recv_timeout(PATIENCE), Ok(SyncScope::Account), "mail arriving");
    assert_eq!(news.recv_timeout(QUIET), Err(RecvTimeoutError::Timeout), "told of once, though not read yet");

    read(&account);
    arrive(&gmail, "Later");
    assert_eq!(news.recv_timeout(PATIENCE), Ok(SyncScope::Account), "each change after told of in turn");

    handle.stop();
    assert_eq!(ended.join().unwrap(), Unwatched::Stopped);
}

#[test]
fn what_a_session_fails_to_read_is_news_again() {
    let gmail = Gmail::new();
    let account = testing::account(&gmail);
    read(&account);
    let (handle, news, ended) = watching(&account, Duration::from_millis(1));
    arrive(&gmail, "New");
    assert_eq!(news.recv_timeout(PATIENCE), Ok(SyncScope::Account));

    gmail.fail_with(503, "{}");
    assert!(account.session().sync(&SyncScope::Account, &SyncState::default()).is_err());
    gmail.heal();
    assert_eq!(news.recv_timeout(PATIENCE), Ok(SyncScope::Account), "it is still to be read");
    assert_eq!(news.recv_timeout(QUIET), Err(RecvTimeoutError::Timeout), "told of once");

    handle.stop();
    assert_eq!(ended.join().unwrap(), Unwatched::Stopped);
}

/// Reads the account on from `state`, as its worker does at the watch's news.
fn read_on(account: &GmailAccount, state: &mut SyncState) -> ChangeSet {
    let changes = account.session().sync(&SyncScope::Account, state).unwrap();
    state.progress.cursor = changes.cursor.clone();
    changes
}

#[test]
fn what_the_history_didnt_show_when_read_is_news_once_more() {
    let gmail = Gmail::new();
    arrive(&gmail, "Before");
    let account = testing::account(&gmail);
    let mut state = SyncState::default();
    while read_on(&account, &mut state).more() {}
    let (handle, news, ended) = watching(&account, Duration::from_millis(1));

    gmail.let_history_fall_behind();
    arrive(&gmail, "Late");
    assert_eq!(news.recv_timeout(PATIENCE), Ok(SyncScope::Account));
    assert_eq!(read_on(&account, &mut state).upserts, [], "its number is told before its record");
    gmail.let_history_catch_up();
    assert_eq!(news.recv_timeout(PATIENCE), Ok(SyncScope::Account), "so it is asked for again");
    assert_eq!(read_on(&account, &mut state).upserts.len(), 1);
    assert_eq!(news.recv_timeout(QUIET), Err(RecvTimeoutError::Timeout), "read, it is no news");

    handle.stop();
    assert_eq!(ended.join().unwrap(), Unwatched::Stopped);
}

#[test]
fn a_number_no_record_comes_to_is_told_of_no_more_than_twice() {
    let gmail = Gmail::new();
    let account = testing::account(&gmail);
    let mut state = SyncState::default();
    while read_on(&account, &mut state).more() {}
    let (handle, news, ended) = watching(&account, Duration::from_millis(1));

    gmail.let_history_fall_behind();
    arrive(&gmail, "Never shown");
    for _ in 0..2 {
        assert_eq!(news.recv_timeout(PATIENCE), Ok(SyncScope::Account));
        read_on(&account, &mut state);
    }
    assert_eq!(news.recv_timeout(QUIET), Err(RecvTimeoutError::Timeout));
    arrive(&gmail, "Next");
    assert_eq!(news.recv_timeout(PATIENCE), Ok(SyncScope::Account), "what changes after it is news again");

    handle.stop();
    assert_eq!(ended.join().unwrap(), Unwatched::Stopped);
}

#[test]
fn a_watch_stopped_while_it_waits_ends_at_once() {
    let account = testing::account(&Gmail::new());
    let (handle, _news, ended) = watching(&account, Duration::from_secs(3600));
    handle.stop();
    assert_eq!(ended.join().unwrap(), Unwatched::Stopped);

    let handle = WatchHandle::new(Pace::EASY);
    handle.stop();
    let mut watch = account.watch();
    assert_eq!(watch.watch(&handle, &mut |_| panic!("no news")), Unwatched::Stopped, "stopped before it started");
}

#[test]
fn a_watch_asks_nothing_until_it_has_waited() {
    let gmail = Gmail::new();
    let (handle, _news, ended) = watching(&testing::account(&gmail), Duration::from_secs(3600));
    thread::sleep(QUIET);
    handle.stop();
    ended.join().unwrap();
    assert!(gmail.asked().is_empty(), "{:?}", gmail.asked());
}

#[test]
fn a_change_made_while_gmail_was_out_of_reach_is_news_once_it_is_back() {
    let gmail = Gmail::new();
    let account = testing::account(&gmail);
    read(&account);
    gmail.cut_off(FetchError::Unreachable("no route to host".to_owned()));
    let (handle, news, ended) = watching(&account, Duration::from_millis(1));
    assert_eq!(news.recv_timeout(QUIET), Err(RecvTimeoutError::Timeout));

    gmail.heal();
    arrive(&gmail, "Meanwhile");
    assert_eq!(news.recv_timeout(PATIENCE), Ok(SyncScope::Account));

    handle.stop();
    assert_eq!(ended.join().unwrap(), Unwatched::Stopped);
}

#[test]
fn gmail_turning_the_account_away_ends_the_watch() {
    let gmail = Gmail::new();
    let account = testing::account(&gmail);
    gmail.fail_with(400, r#"{ "error": { "code": 400, "message": "No.", "status": "FAILED_PRECONDITION" } }"#);
    let ended = account.watch().watch(&WatchHandle::new(Pace::every(Duration::from_millis(1))), &mut |_| {});
    assert!(matches!(ended, Unwatched::Failed(ServerError::Refused(_))), "{ended:?}");
}
