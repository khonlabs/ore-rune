use ore_core::ServerError;

use super::super::testing::{Held, TestServer, keeping, named, note, scope};
use crate::Session;

#[test]
fn one_connection_serves_the_session() {
    let server = TestServer::new();
    server.deliver("INBOX", &note(1), &[]);
    let mut session = server.session();
    session.mailboxes().unwrap();
    Held::default().sync_through(&mut session, &scope("INBOX"));
    session.source(&named("INBOX", 101, 1)).unwrap();
    assert_eq!(server.connections(), 1);
}

#[test]
fn a_mailbox_chosen_already_isnt_chosen_again_to_read_a_message_whole() {
    let server = TestServer::new();
    server.deliver("INBOX", &note(1), &[]);
    let mut session = server.session();
    Held::default().sync_through(&mut session, &scope("INBOX"));
    server.take_commands();
    session.source(&named("INBOX", 101, 1)).unwrap();
    session.source(&named("INBOX", 101, 1)).unwrap();
    let commands = server.take_commands();
    assert!(!commands.iter().any(|command| command.starts_with("SELECT")), "{commands:?}");
}

#[test]
fn a_connection_the_server_dropped_is_made_again_for_the_call() {
    let server = TestServer::new();
    server.deliver("INBOX", &note(1), &[]);
    let mut session = server.session();
    let mut held = Held::default();
    held.sync_through(&mut session, &scope("INBOX"));
    server.hang_up();
    server.deliver("INBOX", &note(2), &[]);
    let synced = held.sync(&mut session, &scope("INBOX"));
    assert_eq!(synced.upserts.len(), 1);
    assert_eq!(held.subjects(), ["Note 2", "Note 1"]);
    assert_eq!(server.connections(), 2);
}

#[test]
fn a_connection_made_before_the_way_opened_again_isnt_used() {
    let server = TestServer::new();
    server.deliver("INBOX", &note(1), &[]);
    let mut session = server.session();
    session.mailboxes().unwrap();
    server.way().reopened();
    server.take_commands();
    session.source(&named("INBOX", 101, 1)).unwrap();
    session.mailboxes().unwrap();
    assert_eq!(server.connections(), 2, "one more, kept from then on");
    let signed_in = server.take_commands().first().is_some_and(|command| command.starts_with("AUTHENTICATE"));
    assert!(signed_in, "nothing is asked on the one from before");
}

#[test]
fn a_new_connection_that_breaks_isnt_made_again() {
    let server = TestServer::new();
    server.hang_up();
    let listed = server.session().mailboxes();
    assert!(matches!(listed, Err(ServerError::Unavailable(_))), "{listed:?}");
    assert_eq!(server.connections(), 1);
}

#[test]
fn a_password_the_server_turns_down_is_sign_in_refused() {
    let server = TestServer::new();
    server.change_password("a new one");
    let listed = server.session().mailboxes();
    assert!(matches!(listed, Err(ServerError::SignInRefused(_))), "{listed:?}");
}

#[test]
fn a_server_too_busy_to_sign_ore_in_doesnt_turn_the_password_down() {
    let server = TestServer::new();
    server.turn_down("AUTHENTICATE", &["NO [ALERT] Too many simultaneous connections. (Failure)"]);
    let listed = server.session().mailboxes();
    assert!(matches!(listed, Err(ServerError::Unavailable(_))), "{listed:?}");

    server.turn_down("AUTHENTICATE", &["* BYE Temporary System Error", "NO System Error (Failure)"]);
    let listed = server.session().mailboxes();
    let Err(ServerError::Unavailable(why)) = listed else { panic!("for now: {listed:?}") };
    assert!(why.contains("Temporary System Error"), "{why}");
}

#[test]
fn a_server_that_lets_go_as_it_refuses_is_asked_again_on_a_new_connection() {
    let server = TestServer::new();
    let mut session = server.session();
    session.mailboxes().unwrap();
    server.turn_down("LIST", &["* BYE Temporary System Error", "NO System Error (Failure)"]);
    session.mailboxes().unwrap();
    assert_eq!(server.connections(), 2);
}

#[test]
fn a_connection_that_serves_nothing_any_more_is_let_go_and_another_made() {
    // Exchange says it to everything: here to the one LIST there is, asked with no extension.
    let server = TestServer::new().without("LIST-EXTENDED");
    let mut session = server.session();
    session.mailboxes().unwrap();
    server.turn_down("LIST", &["BAD User is authenticated but not connected."]);
    session.mailboxes().unwrap();
    assert_eq!(server.connections(), 2);
}

#[test]
fn a_server_that_asks_ore_to_slow_down_isnt_asked_again_at_once() {
    let server = TestServer::new();
    let mut session = server.session();
    session.mailboxes().unwrap();
    server.turn_down("LIST", &["* BYE [OVERQUOTA] Account exceeded command or bandwidth limits.", "NO Failure"]);
    let listed = session.mailboxes();
    assert!(matches!(listed, Err(ServerError::RateLimited(_))), "{listed:?}");
    assert_eq!(server.connections(), 1);
}

#[test]
fn an_account_with_no_password_kept_has_no_credentials_and_reaches_no_server() {
    let server = TestServer::new();
    assert_eq!(server.session_with(keeping(None)).mailboxes(), Err(ServerError::NoCredentials));
    assert_eq!(server.connections(), 0);
}
