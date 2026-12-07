use ore_core::outbox::Failure;
use ore_core::{Address, ServerError};
use ore_mime::builder::Built;
use ore_net::stream::ConnectError;

use super::submit;
use super::testing::{Taken, TestSmtp};
use crate::demo::tests::note;
use crate::imap::testing::keeping;
use crate::{SendError, unreachable};

const PASSWORD: &str = "app-specific password";

fn message() -> Built {
    note(Address::email("anan@example.org"))
}

/// Sends [`message`] through `server`, signed in with the password the account keeps.
fn send(server: &TestSmtp) -> Result<(), SendError> {
    submit(&mut server.submission(keeping(Some(PASSWORD))), &message())
}

/// What a try that failed so comes to in the outbox.
fn failure(sent: Result<(), SendError>) -> Failure {
    sent.expect_err("it failed").failure()
}

#[test]
fn a_message_goes_to_everyone_its_envelope_names_on_a_connection_of_its_own() {
    let server = TestSmtp::new(PASSWORD);
    send(&server).unwrap();

    let message = message();
    let recipients = vec!["ploy@example.com".to_owned(), "anan@example.org".to_owned()];
    let taken = Taken { from: "me@demo.example".to_owned(), recipients, message: message.bytes.clone() };
    assert_eq!(server.taken(), [taken], "Bcc in the envelope alone");
    assert!(!String::from_utf8_lossy(&message.bytes).contains("anan@"), "the message names no Bcc");
    let commands = server.commands();
    assert!(commands.iter().any(|command| command.starts_with("AUTH PLAIN ")), "signed in: {commands:?}");
    assert_eq!(commands.last().map(String::as_str), Some("QUIT"), "and closed");

    send(&server).unwrap();
    assert_eq!((server.taken().len(), server.connections()), (2, 2));
}

#[test]
fn credentials_turned_down_or_missing_want_the_person_to_sign_in() {
    let server = TestSmtp::new("another password");
    let refused = send(&server);
    assert!(matches!(refused, Err(SendError::TurnedBack(ServerError::SignInRefused(_)))), "{refused:?}");
    assert!(refused.unwrap_err().wants_sign_in());

    let connections = server.connections();
    let missing = submit(&mut server.submission(keeping(None)), &message());
    assert_eq!(missing, Err(SendError::TurnedBack(ServerError::NoCredentials)));
    assert!(server.taken().is_empty());
    assert_eq!(server.connections(), connections, "no password, no connection");
}

#[test]
fn a_server_that_may_take_it_later_is_tried_again_later() {
    for (command, reply) in [
        ("AUTH", "454 4.7.0 Temporary authentication failure"),
        ("MAIL", "421 4.3.2 Too busy, try later"),
        ("RCPT", "450 4.2.0 Greylisted, come back soon"),
        (".", "451 4.3.0 Local error"),
    ] {
        let server = TestSmtp::new(PASSWORD);
        server.answer(command, reply);
        let Failure::Later(why) = failure(send(&server)) else { panic!("{command}: later") };
        assert!(why.contains(&reply[..3]), "{command}: says why: {why}");
        assert!(server.taken().is_empty(), "{command}");
    }
}

#[test]
fn a_server_that_never_finishes_making_the_connection_private_is_tried_again_later() {
    let quiet = ConnectError::Unreachable("The server took too long to answer.".to_owned());
    let why = "The server couldn’t be reached: The server took too long to answer.".to_owned();
    assert_eq!(failure(Err(SendError::TurnedBack(unreachable(quiet)))), Failure::Later(why));
}

#[test]
fn a_server_that_wont_take_it_turns_it_back_for_good() {
    for (command, reply) in [
        ("MAIL", "553 5.7.1 Sender not allowed"),
        ("RCPT", "550 5.1.1 No such user"),
        (".", "554 5.7.1 Looks like spam"),
    ] {
        let server = TestSmtp::new(PASSWORD);
        server.answer(command, reply);
        let Failure::Refused(why) = failure(send(&server)) else { panic!("{command}: for good") };
        assert!(why.contains(&reply[..3]), "{command}: says why: {why}");
        assert_eq!(server.commands().last().map(String::as_str), Some("QUIT"), "{command}: still talking");
    }

    let server = TestSmtp::new(PASSWORD);
    server.answer("RCPT", "550 5.1.1 No such user");
    let Err(SendError::TurnedBack(ServerError::Refused(why))) = send(&server) else { panic!("refused") };
    assert!(why.contains("ploy@example.com"), "names whom: {why}");
}

#[test]
fn a_message_whose_answer_never_came_may_have_gone() {
    let server = TestSmtp::new(PASSWORD);
    server.hang_up_after_message();
    let Failure::Uncertain(why) = failure(send(&server)) else { panic!("may have gone") };
    assert!(why.contains("may have gone"), "{why}");
}
