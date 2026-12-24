use ore_core::ServerError;

use crate::Session;
use crate::imap::testing::TestServer;

#[test]
fn a_server_is_told_which_program_signed_in_before_a_mailbox_is_opened() {
    let server = TestServer::new().offering("ID");
    server.session().mailboxes().unwrap();
    let commands = server.take_commands();
    let said: Vec<&str> = commands.iter().map(|command| command.split(' ').next().unwrap()).collect();
    assert_eq!(said[..4], ["AUTHENTICATE", "CAPABILITY", "ID", "LIST"]);
    assert!(commands[2].starts_with("ID (\"name\" \"Ore\" \"version\" "), "{commands:?}");
}

#[test]
fn a_server_with_no_room_for_a_connection_is_unavailable() {
    let server = TestServer::new();
    server.turn_sign_ins_away("NO Too many simultaneous connections");
    let listed = server.session().mailboxes();
    assert!(matches!(listed, Err(ServerError::Unavailable(_))), "{listed:?}");
    server.turn_sign_ins_away("NO [LIMIT] LOGIN Rate limit hit");
    let listed = server.session().mailboxes();
    assert!(matches!(listed, Err(ServerError::RateLimited(_))), "{listed:?}");
}
