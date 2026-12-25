use ore_core::outbox::Failure;
use ore_core::{Address, OutgoingAttachment, OutgoingMessage, ServerError, Stamp, Timestamp, TurnedDown};
use ore_mime::builder::{self, Built, Purpose};
use ore_mime::message::ParsedMessage;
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
    let taken = Taken { from: "me@demo.example".to_owned(), recipients, message: message.bytes() };
    assert_eq!(server.taken(), [taken], "Bcc in the envelope alone");
    assert!(!String::from_utf8_lossy(&message.bytes()).contains("anan@"), "the message names no Bcc");
    let commands = server.commands();
    assert!(commands.iter().any(|command| command.starts_with("AUTH PLAIN ")), "signed in: {commands:?}");
    assert_eq!(commands.last().map(String::as_str), Some("QUIT"), "and closed");

    send(&server).unwrap();
    assert_eq!((server.taken().len(), server.connections()), (2, 2));
}

#[test]
fn an_attached_message_keeps_its_eight_bit_text_and_goes_in_ascii_where_the_server_takes_no_other() {
    let enclosed = "From: ploy@example.com\r\nSubject: Lunch\r\n\r\nเที่ยงนี้ที่เดิม\r\n";
    let forward = OutgoingMessage {
        from: Address::new("Me", "me@demo.example"),
        to: vec![Address::email("ploy@example.com")],
        attachments: vec![OutgoingAttachment {
            name: "Lunch.eml".to_owned(),
            mime_type: "message/rfc822".to_owned(),
            data: enclosed.as_bytes().into(),
        }],
        ..OutgoingMessage::default()
    };
    let stamp = Stamp { date: Timestamp::from_second(1_796_428_800).unwrap(), unique: 1 };
    let message = builder::build(&forward, Purpose::Transmission, stamp);
    // What the server says it takes, and what the attachment arrives as.
    let greetings = [
        (None, " BODY=8BITMIME", "message/rfc822"),
        (Some("250-smtp.example.com\r\n250 AUTH PLAIN"), "", "application/octet-stream"),
    ];
    for (greeting, said, mime_type) in greetings {
        let server = TestSmtp::new(PASSWORD);
        if let Some(greeting) = greeting {
            server.answer("EHLO", greeting);
        }

        submit(&mut server.submission(keeping(Some(PASSWORD))), &message).unwrap();

        let commands = server.commands();
        let from = commands.iter().find(|command| command.starts_with("MAIL FROM:")).unwrap();
        assert!(from.ends_with(said) && from.contains("8BITMIME") != said.is_empty(), "{from}");
        let [taken] = server.taken().try_into().unwrap();
        assert_eq!(taken.message.is_ascii(), said.is_empty());
        let arrived = ParsedMessage::parse(&taken.message);
        let [file] = arrived.attachments().try_into().unwrap();
        assert_eq!((file.sent_filename(), file.mime_type()), (Some("Lunch.eml"), mime_type));
        assert_eq!(file.decoded().as_ref(), enclosed.as_bytes(), "byte for byte");
    }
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

/// A server that refuses Ore before it is told of a message refuses no message.
#[test]
fn a_server_that_wont_serve_anyone_is_tried_again_later() {
    for (command, reply) in [
        ("", "554 5.3.2 No service here"),
        ("", "421 4.3.2 Too many connections"),
        ("", "SSH-2.0-OpenSSH_9.9"),
        ("EHLO", "502 5.5.1 Unknown command"),
        ("EHLO", "250-smtp.example.com\r\n250 AUTH GSSAPI"),
        ("AUTH", "454 4.7.0 Temporary authentication failure"),
        ("AUTH", "what?"),
        ("MAIL", "421 4.3.2 Too busy, try later"),
        ("MAIL", "what?"),
        ("RCPT", "421 4.7.0 Too many errors"),
        ("DATA", "451 4.3.0 Local error"),
        ("DATA", "what?"),
        (".", "451 4.3.0 Local error"),
    ] {
        let server = TestSmtp::new(PASSWORD);
        server.answer(command, reply);
        let failed = send(&server);
        assert!(matches!(failed, Err(SendError::TurnedBack(ServerError::Unavailable(_)))), "{command}: {failed:?}");
        assert!(server.taken().is_empty(), "{command}");
    }
}

#[test]
fn whatever_code_turns_a_password_down_wants_the_person_to_sign_in() {
    for reply in ["535 5.7.8 Wrong password", "534 5.7.9 App password required", "550 5.7.1 Access denied", "500 No"] {
        let server = TestSmtp::new(PASSWORD);
        server.answer("AUTH", reply);
        assert!(send(&server).unwrap_err().wants_sign_in(), "{reply}");
    }
}

#[test]
fn a_recipient_put_off_or_refused_is_named_and_the_message_goes_to_no_one() {
    let down = |address: &str, said: &str| TurnedDown { address: address.to_owned(), said: said.to_owned() };
    let (grey, ghost) = ("450 4.2.0 Greylisted, come back soon", "550 5.1.1 No such user");
    let of = |replies: &[&str]| {
        let server = TestSmtp::new(PASSWORD);
        for reply in replies {
            server.answer("RCPT", reply);
        }
        let Err(SendError::TurnedBack(error)) = send(&server) else { panic!("{replies:?}: turned back") };
        assert!(server.taken().is_empty(), "{replies:?}");
        assert_eq!(server.commands().last().map(String::as_str), Some("QUIT"), "{replies:?}: still talking");
        error
    };
    let put_off = of(&[grey]);
    assert_eq!(put_off, ServerError::RecipientsPutOff(vec![down("ploy@example.com", grey)]));
    assert!(!put_off.stops_all(), "the rest of the account's mail goes");
    assert!(
        matches!(SendError::TurnedBack(put_off).failure(), Failure::Later(why) if why.contains("ploy@example.com"))
    );

    let refused = of(&[ghost]);
    assert_eq!(refused, ServerError::RecipientsRefused(vec![down("ploy@example.com", ghost)]));
    assert!(
        matches!(SendError::TurnedBack(refused).failure(), Failure::Refused(why) if why.contains("ploy@example.com"))
    );

    let both = of(&[ghost, ghost]);
    let each = vec![down("ploy@example.com", ghost), down("anan@example.org", ghost)];
    assert_eq!(both, ServerError::RecipientsRefused(each));
    let mixed = of(&[grey, ghost]);
    let never = "one never to go keeps it from going, whoever is put off";
    assert_eq!(mixed, ServerError::RecipientsRefused(vec![down("anan@example.org", ghost)]), "{never}");
}

#[test]
fn a_server_that_never_finishes_making_the_connection_private_is_tried_again_later() {
    let quiet = ConnectError::Unreachable("The server took too long to answer.".to_owned());
    let why = "The server couldn’t be reached: The server took too long to answer.".to_owned();
    assert_eq!(failure(Err(SendError::TurnedBack(unreachable(quiet)))), Failure::Later(why));
}

#[test]
fn a_server_that_wont_take_it_turns_it_back_for_good() {
    for (command, reply) in [("MAIL", "553 5.7.1 Sender not allowed"), (".", "554 5.7.1 Looks like spam")] {
        let server = TestSmtp::new(PASSWORD);
        server.answer(command, reply);
        let Failure::Refused(why) = failure(send(&server)) else { panic!("{command}: for good") };
        assert!(why.contains(reply), "{command}: says why: {why}");
        assert_eq!(server.commands().last().map(String::as_str), Some("QUIT"), "{command}: still talking");
    }
}

#[test]
fn a_message_whose_answer_never_came_may_have_gone() {
    let server = TestSmtp::new(PASSWORD);
    server.hang_up_after_message();
    let Failure::Uncertain(why) = failure(send(&server)) else { panic!("may have gone") };
    assert!(why.contains("may have gone"), "{why}");
}
