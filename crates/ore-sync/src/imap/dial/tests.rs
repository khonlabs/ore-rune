use ore_core::ServerError;
use ore_imap::{Code, Condition, State};

use super::is_passing;
use crate::Session;
use crate::imap::testing::TestServer;

fn no(code: Option<Code>, text: &str) -> State {
    State { condition: Condition::No, code, text: text.to_owned() }
}

#[test]
fn a_no_that_passes_isnt_taken_for_a_wrong_password() {
    for text in [
        "Too many simultaneous connections",
        "Maximum number of simultaneous connections exceeded",
        "Temporary authentication failure",
        "Server is busy, try again later",
        "Service temporarily unavailable",
    ] {
        assert!(is_passing(&no(None, text)), "{text}");
        assert!(is_passing(&no(Some(Code::Alert), text)), "{text}");
    }
    assert!(is_passing(&no(Some(Code::Limit), "LOGIN Rate limit hit")));
    for text in ["Invalid credentials (Failure)", "LOGIN failed. Please try again.", ""] {
        assert!(!is_passing(&no(None, text)), "{text}");
    }
    let wrong = no(Some(Code::SignInRefused), "Authentication failed, too many tries");
    assert!(!is_passing(&wrong), "its code says which it is");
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
