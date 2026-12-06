use std::sync::Arc;

use ore_core::{AccountId, ServerError};
use ore_keychain::MemoryKeychain;

use super::super::testing::{Held, TestServer, named, note, scope};
use crate::{Credentials, Session};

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
    assert_eq!(synced.changes.upserts.len(), 1);
    assert_eq!(held.subjects(), ["Note 2", "Note 1"]);
    assert_eq!(server.connections(), 2);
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
fn an_account_with_no_password_kept_has_no_credentials() {
    let server = TestServer::new();
    let credentials = Credentials::new(Arc::new(MemoryKeychain::new()), AccountId(1));
    assert_eq!(server.session_with(credentials).mailboxes(), Err(ServerError::NoCredentials));
}
