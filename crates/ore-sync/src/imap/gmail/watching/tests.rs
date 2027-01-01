use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use ore_core::{ServerError, SyncScope};

use super::GmailImapWatch;
use crate::imap::testing::gmail::{ALL_MAIL, SPAM, TRASH};
use crate::imap::testing::{Idle, PASSWORD, TestDial, TestServer, keeping, note};
use crate::{Pace, Unwatched, Watch, WatchHandle};

/// Longer than a watch wanted at once could take to ask.
const PATIENCE: Duration = Duration::from_secs(10);
/// Long enough for a watch wanted at once to have asked.
const QUIET: Duration = Duration::from_millis(50);

/// A watch of `server`, signed in with the account's password.
fn watching(server: &TestServer) -> GmailImapWatch<TestDial> {
    GmailImapWatch::new(server.dial(keeping(Some(PASSWORD))), server.timer())
}

/// How often a watch of `server` told of the account until it ended, its start among them, and why
/// it ended.
fn watch(server: &TestServer) -> (usize, Unwatched) {
    let mut heard = Vec::new();
    let ended = watching(server).watch(&WatchHandle::new(Pace::EASY), &mut |scope| heard.push(scope));
    assert!(heard.iter().all(|scope| *scope == SyncScope::Account), "{heard:?}");
    (heard.len(), ended)
}

/// How often `server` was asked `command` since the last look.
fn asked(server: &TestServer, command: &str) -> usize {
    server.take_commands().iter().filter(|sent| sent.starts_with(command)).count()
}

/// Why a watch ends when the server hangs up once nothing more is to happen.
fn hung_up(ended: &Unwatched) -> bool {
    matches!(ended, Unwatched::Failed(ServerError::Unavailable(_)))
}

#[test]
fn what_arrives_in_all_mail_is_news_as_it_does() {
    let server = TestServer::gmail();
    server.while_idle([Idle::Deliver { mailbox: ALL_MAIL, source: note(1) }]);
    let (heard, ended) = watch(&server);
    assert_eq!(heard, 2, "its start, then what arrived");
    assert!(hung_up(&ended), "{ended:?}");
    assert_eq!(asked(&server, "EXAMINE \"[Gmail]/All Mail\""), 1, "told unasked");
}

#[test]
fn what_gmail_says_nothing_of_is_news_once_the_watch_asks() {
    let server = TestServer::gmail();
    server.deliver_labelled(ALL_MAIL, &note(1), &[], &["\\Inbox"]);
    server.deliver(SPAM, &note(2), &[]);
    server.while_idle([
        Idle::Deliver { mailbox: TRASH, source: note(3) },
        Idle::Expunge { mailbox: SPAM, uid: 1 },
        Idle::Label { uid: 1, labels: &["Work"] },
        Idle::Quiet,
    ]);
    assert_eq!(watch(&server).0, 4, "its start and each change, and nothing of a quiet account");
}

#[test]
fn what_gmail_told_of_is_told_of_once_more_as_the_watch_asks() {
    let server = TestServer::gmail();
    server.while_idle([Idle::Deliver { mailbox: ALL_MAIL, source: note(1) }, Idle::Quiet, Idle::Quiet]);
    assert_eq!(watch(&server).0, 3);
}

#[test]
fn a_quiet_watch_wakes_only_to_ask_or_to_look_at_whether_it_is_wanted_sooner() {
    for (pace, wakes) in [(Pace::CLOSE, 1), (Pace::EASY, 3)] {
        let server = TestServer::gmail();
        server.while_idle([Idle::Quiet]);
        watching(&server).watch(&WatchHandle::new(pace), &mut |_| {});
        assert_eq!(server.timer().waits(), vec![Pace::CLOSE.wait(); wakes], "{pace:?}");
    }
}

#[test]
fn a_closer_pace_has_the_watch_ask_without_connecting_again() {
    let server = TestServer::gmail();
    server.while_idle([Idle::Quiet]);
    // A pace at which it never comes to ask in its turn.
    let handle = WatchHandle::new(Pace::every(Duration::MAX));
    let (tell, heard) = mpsc::channel();
    let (mut watch, held) = (watching(&server), handle.clone());
    let ended = thread::spawn(move || watch.watch(&held, &mut |scope| tell.send(scope).unwrap()));
    heard.recv_timeout(PATIENCE).expect("its start is news");

    server.deliver(TRASH, &note(1), &[]);
    assert!(heard.recv_timeout(QUIET).is_err(), "nothing is asked yet");
    handle.set_pace(Pace::EASY);
    heard.recv_timeout(PATIENCE).expect("a closer pace asks at once");
    assert!(hung_up(&ended.join().unwrap()));
    assert_eq!(server.connections(), 1);
}

#[test]
fn a_folder_gmail_wont_say_how_it_stands_is_left_out() {
    let server = TestServer::gmail();
    server.hide(TRASH);
    server.break_mailbox(SPAM);
    server.while_idle([Idle::Deliver { mailbox: ALL_MAIL, source: note(1) }, Idle::Quiet, Idle::Quiet]);
    let (heard, ended) = watch(&server);
    assert_eq!(heard, 3, "All Mail is watched all the same");
    assert!(hung_up(&ended), "{ended:?}");
    assert!(!server.take_commands().iter().any(|command| command.contains(TRASH)), "none is asked of one not shown");
}

#[test]
fn a_watch_told_it_asks_too_much_ends() {
    let server = TestServer::gmail();
    server.while_idle([Idle::Quiet]);
    server.turn_down("STATUS", &["NO [THROTTLED] Slow down"]);
    let (heard, ended) = watch(&server);
    assert_eq!(heard, 0);
    assert!(matches!(ended, Unwatched::Failed(ServerError::RateLimited { .. })), "{ended:?}");
}

#[test]
fn gmail_without_idle_is_unsupported() {
    assert_eq!(watch(&TestServer::gmail().without("IDLE")), (0, Unwatched::Unsupported));
}

#[test]
fn an_account_whose_all_mail_isnt_shown_cant_be_watched() {
    let server = TestServer::gmail();
    server.hide(ALL_MAIL);
    let (heard, ended) = watch(&server);
    assert_eq!(heard, 0);
    let Unwatched::Failed(ServerError::Refused(why)) = ended else { panic!("refused: {ended:?}") };
    assert!(why.contains("Show in IMAP"), "{why}");
    assert_eq!(asked(&server, "IDLE"), 0);
}
