use std::time::Duration;

use ore_core::{ServerError, SyncScope};

use super::{ImapWatch, RENEW, TURNS};
use crate::imap::testing::{Idle, PASSWORD, TestDial, TestServer, keeping, note, scope};
use crate::{Pace, Unwatched, Watch, WatchHandle};

/// A watch of `server`'s Inbox, signed in with the account's password.
fn watching(server: &TestServer) -> ImapWatch<TestDial> {
    ImapWatch::new(server.dial(keeping(Some(PASSWORD))), server.timer())
}

/// What a watch of `server` heard until it ended, its start first, and why it ended.
fn watch(server: &TestServer) -> (Vec<SyncScope>, Unwatched) {
    let mut heard = Vec::new();
    let ended = watching(server).watch(&WatchHandle::new(Pace::EASY), &mut |scope| heard.push(scope));
    (heard, ended)
}

/// The first word of each command `server` was sent since the last look: what was asked.
fn asked(server: &TestServer) -> Vec<String> {
    let commands = server.take_commands();
    commands.iter().map(|command| command.split(' ').next().unwrap_or_default().to_owned()).collect()
}

/// Why a watch ends when the server hangs up once nothing more is to happen.
fn hung_up(ended: &Unwatched) -> bool {
    matches!(ended, Unwatched::Failed(ServerError::Unavailable(_)))
}

#[test]
fn what_came_before_the_watch_began_is_news_as_it_begins() {
    let server = TestServer::new();
    // Between the pass that read the Inbox and the watch: nothing in IDLE will tell of it.
    server.deliver("INBOX", &note(1), &[]);
    server.while_idle([Idle::Quiet]);
    assert_eq!(watch(&server).0, [scope("INBOX")]);
}

#[test]
fn mail_arriving_in_the_inbox_is_news_of_its_scope() {
    let server = TestServer::new();
    server.while_idle([Idle::Deliver { mailbox: "INBOX", source: note(1) }]);
    let (heard, ended) = watch(&server);
    assert_eq!(heard, [scope("INBOX"), scope("INBOX")]);
    assert!(hung_up(&ended), "{ended:?}");
    let mut asked = asked(&server);
    asked.retain(|command| command != "STATUS");
    assert_eq!(asked, ["AUTHENTICATE", "CAPABILITY", "LIST", "EXAMINE", "IDLE", "DONE", "IDLE"]);
}

#[test]
fn flags_changed_and_mail_deleted_elsewhere_are_news_too() {
    let server = TestServer::new();
    server.deliver("INBOX", &note(1), &[]);
    server.deliver("INBOX", &note(2), &[]);
    server.while_idle([
        Idle::Flag { mailbox: "INBOX", uid: 1, flags: &["\\Seen"] },
        Idle::Expunge { mailbox: "INBOX", uid: 2 },
    ]);
    let (heard, _) = watch(&server);
    assert_eq!(heard, [scope("INBOX"), scope("INBOX"), scope("INBOX")]);
}

#[test]
fn a_quiet_inbox_is_waited_on_afresh_without_news() {
    let server = TestServer::new();
    server.while_idle([Idle::Quiet, Idle::Quiet]);
    let (heard, ended) = watch(&server);
    assert_eq!(heard, [scope("INBOX")], "its start alone");
    assert!(hung_up(&ended), "{ended:?}");
    let asked = asked(&server);
    assert_eq!(asked[asked.len() - 5..], ["IDLE", "DONE", "IDLE", "DONE", "IDLE"]);
}

#[test]
fn mail_moved_out_of_the_inbox_elsewhere_is_news_of_where_it_went() {
    for server in [TestServer::new(), TestServer::new().offering("LIST-STATUS")] {
        server.deliver("INBOX", &note(1), &[]);
        server.deliver("INBOX", &note(2), &[]);
        server.while_idle([
            Idle::Move { mailbox: "INBOX", uid: 1, to: "Archive" },
            Idle::Move { mailbox: "INBOX", uid: 2, to: "Trash" },
        ]);
        let news = ["INBOX", "INBOX", "Archive", "INBOX", "Trash"].map(scope);
        assert_eq!(watch(&server).0, news);
    }
}

/// iCloud says so by the UIDs of what went (VANISHED), not by message numbers (EXPUNGE).
#[test]
fn mail_deleted_on_a_phone_is_news_of_where_it_was_and_where_it_went() {
    for server in [TestServer::icloud(), TestServer::icloud().without("LIST-STATUS")] {
        server.deliver("INBOX", &note(1), &[]);
        server.deliver("INBOX", &note(2), &[]);
        server.while_idle([
            Idle::Move { mailbox: "INBOX", uid: 1, to: "Deleted Messages" },
            Idle::Expunge { mailbox: "INBOX", uid: 2 },
        ]);
        assert_eq!(watch(&server).0, ["INBOX", "INBOX", "Deleted Messages", "INBOX"].map(scope));
    }
}

#[test]
fn what_changes_in_another_mailbox_is_news_where_the_server_says_how_all_stand_at_once() {
    let elsewhere = [
        Idle::Deliver { mailbox: "Sent", source: note(2) },
        Idle::Flag { mailbox: "Archive", uid: 1, flags: &["\\Flagged"] },
        Idle::Quiet,
    ];
    let server = TestServer::new().offering("LIST-STATUS");
    server.deliver("Archive", &note(1), &[]);
    server.while_idle(elsewhere.clone());
    assert_eq!(watch(&server).0, ["INBOX", "Sent", "Archive"].map(scope));

    let server = TestServer::new();
    server.deliver("Archive", &note(1), &[]);
    server.while_idle(elsewhere);
    assert_eq!(watch(&server).0, [scope("INBOX")], "asked of each in turn, it waits for the next pass");
}

/// Each thing the Inbox says ends the wait it is said in: counted from there, a look at the others
/// would never come due while it has much to say.
#[test]
fn a_busy_inbox_doesnt_put_off_the_look_at_the_others() {
    let server = TestServer::new().offering("LIST-STATUS");
    server.while_idle((0..6).map(|n| Idle::Deliver { mailbox: "INBOX", source: note(n) }));
    let mut heard = Vec::new();
    watching(&server).watch(&WatchHandle::new(Pace::every(Duration::from_secs(2))), &mut |scope| {
        if heard.is_empty() {
            server.deliver("Sent", &note(9), &[]);
        }
        heard.push(scope);
        server.timer().pass(Duration::from_secs(1));
    });
    let inbox = || scope("INBOX");
    assert_eq!(heard[..6], [inbox(), inbox(), inbox(), inbox(), inbox(), scope("Sent")]);
}

#[test]
fn a_quiet_watch_wakes_only_to_look_at_whether_it_is_wanted_sooner() {
    let server = TestServer::new().offering("LIST-STATUS");
    server.while_idle([Idle::Quiet]);
    watch(&server);
    assert_eq!(server.timer().waits(), [Pace::CLOSE.wait(); 6], "between two looks, {TURNS} turns apart at ease");

    let server = TestServer::new();
    server.while_idle([Idle::Quiet]);
    watch(&server);
    assert_eq!(server.timer().waits(), [RENEW], "it only listens");
}

#[test]
fn a_person_back_at_ore_has_the_others_looked_at_at_once() {
    let server = TestServer::new().offering("LIST-STATUS");
    server.while_idle([Idle::Deliver { mailbox: "INBOX", source: note(1) }, Idle::Quiet]);
    // A pace at which it never comes to look in its turn.
    let handle = WatchHandle::new(Pace::every(Duration::MAX));
    let mut heard = Vec::new();
    watching(&server).watch(&handle, &mut |scope| {
        heard.push(scope);
        if heard.len() == 2 {
            server.deliver("Sent", &note(2), &[]);
            handle.set_pace(Pace::CLOSE);
        }
    });
    assert_eq!(heard, ["INBOX", "INBOX", "Sent"].map(scope));
}

#[test]
fn mail_that_comes_while_the_other_mailboxes_are_looked_at_isnt_missed() {
    let server = TestServer::new().offering("LIST-STATUS");
    server.while_idle([Idle::Quiet, Idle::Quiet]);
    server.arriving_at("LIST \"\" \"*\" RETURN (STATUS", note(1));
    assert_eq!(watch(&server).0, [scope("INBOX"), scope("INBOX")]);
}

#[test]
fn the_inbox_is_watched_by_the_name_the_server_lists_it_under() {
    let server = TestServer::new();
    server.while_idle([Idle::Deliver { mailbox: "INBOX", source: note(1) }]);
    server.take_commands();
    watch(&server);
    let commands = server.take_commands();
    assert!(commands.iter().any(|command| command.starts_with("EXAMINE \"INBOX\"")), "looked at alone: {commands:?}");
}

#[test]
fn stopping_ends_the_watch_once_its_wait_is_over() {
    let server = TestServer::new();
    server.while_idle([Idle::Deliver { mailbox: "INBOX", source: note(1) }, Idle::Quiet]);
    let handle = WatchHandle::new(Pace::EASY);
    let mut heard = Vec::new();
    let ended = watching(&server).watch(&handle, &mut |scope| {
        heard.push(scope);
        if heard.len() == 2 {
            handle.stop();
        }
    });
    assert_eq!((heard.len(), ended), (2, Unwatched::Stopped));
    assert_eq!(asked(&server).last().map(String::as_str), Some("DONE"), "no wait starts once stopped");
}

#[test]
fn a_watch_stopped_before_it_starts_reaches_no_one() {
    let server = TestServer::new();
    let handle = WatchHandle::new(Pace::EASY);
    handle.stop();
    assert_eq!(watching(&server).watch(&handle, &mut |_| {}), Unwatched::Stopped);
    assert_eq!(server.connections(), 0);
}

#[test]
fn a_server_that_doesnt_say_when_mail_comes_is_asked_how_its_mailboxes_stand() {
    let at_once = TestServer::new().without("IDLE").offering("LIST-STATUS");
    for (server, told) in [(TestServer::new().without("IDLE"), "INBOX"), (at_once, "Archive")] {
        let handle = WatchHandle::new(Pace::every(Duration::from_millis(1)));
        let mut heard = Vec::new();
        let ended = watching(&server).watch(&handle, &mut |scope| {
            match heard.len() {
                0 => drop(server.deliver(told, &note(1), &[])),
                _ => handle.stop(),
            }
            heard.push(scope);
        });
        assert_eq!((heard, ended), (vec![scope("INBOX"), scope(told)], Unwatched::Stopped));
        assert!(!asked(&server).contains(&"EXAMINE".to_owned()), "nothing is chosen to wait on");
    }
}

#[test]
fn a_password_turned_down_fails_the_watch() {
    let server = TestServer::new();
    let mut watch = ImapWatch::new(server.dial(keeping(Some("a wrong password"))), server.timer());
    let ended = watch.watch(&WatchHandle::new(Pace::EASY), &mut |_| {});
    assert!(matches!(ended, Unwatched::Failed(ServerError::SignInRefused(_))), "{ended:?}");
}

#[test]
fn a_server_that_lets_go_while_ore_waits_fails_the_watch_saying_why() {
    let server = TestServer::new();
    server.while_idle([Idle::Bye]);
    let (_, ended) = watch(&server);
    let Unwatched::Failed(ServerError::Unavailable(why)) = ended else { panic!("failed: {ended:?}") };
    assert!(why.contains("Autologout"), "{why}");
}
