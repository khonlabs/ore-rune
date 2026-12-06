use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use ore_core::{ServerError, SyncScope, SyncState, Timestamp};
use ore_net::FetchError;

use super::GmailWatch;
use crate::gmail::GmailAccount;
use crate::gmail::testing::{self, Gmail, message};
use crate::{Session, Stop, Unwatched, Watch};

/// Long enough for a watch asking every millisecond to have asked many times.
const QUIET: Duration = Duration::from_millis(50);
/// Longer than a watch asking every millisecond could take to tell of a change.
const PATIENCE: Duration = Duration::from_secs(10);

/// `account`'s watch, asking every `every`, on a thread of its own: what stops it, its news as it
/// hears it, and why it ends.
fn watching(account: &GmailAccount, every: Duration) -> (Stop, Receiver<SyncScope>, JoinHandle<Unwatched>) {
    let mut watch = GmailWatch { every, ..account.watch() };
    let stop = Stop::new();
    let stopping = stop.clone();
    let (tell, news) = mpsc::channel();
    let ended = thread::spawn(move || watch.watch(&stopping, &mut |scope| _ = tell.send(scope)));
    (stop, news, ended)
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
    let (stop, news, ended) = watching(&account, Duration::from_millis(1));
    assert_eq!(news.recv_timeout(QUIET), Err(RecvTimeoutError::Timeout), "what was read is no news");

    arrive(&gmail, "After");
    assert_eq!(news.recv_timeout(PATIENCE), Ok(SyncScope::Account), "mail arriving");
    assert_eq!(news.recv_timeout(QUIET), Err(RecvTimeoutError::Timeout), "told of once, though not read yet");

    read(&account);
    arrive(&gmail, "Later");
    assert_eq!(news.recv_timeout(PATIENCE), Ok(SyncScope::Account), "each change after told of in turn");

    stop.stop();
    assert_eq!(ended.join().unwrap(), Unwatched::Stopped);
}

#[test]
fn a_watch_stopped_while_it_waits_ends_at_once() {
    let account = testing::account(&Gmail::new());
    let (stop, _news, ended) = watching(&account, Duration::from_secs(3600));
    stop.stop();
    assert_eq!(ended.join().unwrap(), Unwatched::Stopped);

    let stop = Stop::new();
    stop.stop();
    let mut watch = GmailWatch { every: Duration::from_secs(3600), ..account.watch() };
    assert_eq!(watch.watch(&stop, &mut |_| panic!("no news")), Unwatched::Stopped, "stopped before it started");
}

#[test]
fn a_watch_asks_nothing_until_it_has_waited() {
    let gmail = Gmail::new();
    let (stop, _news, ended) = watching(&testing::account(&gmail), Duration::from_secs(3600));
    thread::sleep(QUIET);
    stop.stop();
    ended.join().unwrap();
    assert!(gmail.asked().is_empty(), "{:?}", gmail.asked());
}

#[test]
fn gmail_out_of_reach_ends_the_watch() {
    let gmail = Gmail::new();
    let account = testing::account(&gmail);
    read(&account);
    gmail.cut_off(FetchError::Unreachable("no route to host".to_owned()));
    let mut watch = GmailWatch { every: Duration::from_millis(1), ..account.watch() };
    let ended = watch.watch(&Stop::new(), &mut |_| panic!("no news"));
    assert!(matches!(ended, Unwatched::Failed(ServerError::Unavailable(_))), "{ended:?}");
}
