use ore_core::ServerError;

use crate::Session;
use crate::imap::testing::TestServer;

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
