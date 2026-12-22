use super::Client;
use crate::testing::{Wire, client, sent};
use crate::{Error, Reply};

#[test]
fn the_greeting_and_hello_say_what_the_server_offers() {
    let client = client(&["PIPELINING", "SIZE 35882577", "STARTTLS", "8BITMIME"], "");
    assert_eq!(client.connection().sent(), "EHLO [127.0.0.1]\r\n");
    assert!(client.offers("starttls") && client.offers("SIZE"));
    assert!(!client.offers("SMTPUTF8"));
    assert_eq!(client.size_limit(), Some(35_882_577));
}

#[test]
fn a_size_of_nothing_is_no_limit() {
    assert_eq!(client(&["SIZE"], "").size_limit(), None);
    assert_eq!(client(&["SIZE 0"], "").size_limit(), None);
}

#[test]
fn a_server_that_turns_ore_away_says_why() {
    let refused = Client::greet(Wire::new("554 No SMTP service here\r\n")).err();
    assert_eq!(refused, Some(Error::Refused(Reply { code: 554, lines: vec!["No SMTP service here".into()] })));
}

#[test]
fn a_server_that_wont_hear_hello_says_why() {
    let refused = Client::greet(Wire::new("220 ready\r\n502 Command not implemented\r\n")).err();
    assert!(matches!(refused, Some(Error::Refused(Reply { code: 502, .. }))));
}

#[test]
fn starttls_gives_the_connection_back_to_be_made_private() {
    let client = client(&["STARTTLS"], "220 2.0.0 Ready to start TLS\r\n");
    let wire = match client.start_tls() {
        Ok(wire) => wire,
        Err(error) => panic!("the server agreed: {error}"),
    };
    assert_eq!(wire.sent(), "EHLO [127.0.0.1]\r\nSTARTTLS\r\n");
}

#[test]
fn starttls_refuses_what_came_before_privacy() {
    let client = client(&["STARTTLS"], "220 Ready\r\n250 injected\r\n");
    assert!(matches!(client.start_tls(), Err(Error::Garbled(_))));
}

#[test]
fn starttls_needs_a_server_that_offers_it() {
    let client = client(&["AUTH PLAIN"], "");
    assert!(matches!(client.start_tls(), Err(Error::Unsupported(_))));
}

#[test]
fn after_starttls_hello_comes_again() {
    let client = match Client::after_start_tls(Wire::new("250-smtp.example.com\r\n250 AUTH PLAIN\r\n")) {
        Ok(client) => client,
        Err(error) => panic!("hello is heard: {error}"),
    };
    assert_eq!(client.connection().sent(), "EHLO [127.0.0.1]\r\n");
    assert!(client.offers("AUTH"));
}

#[test]
fn sign_in_uses_plain_where_offered() {
    let mut client = client(&["AUTH LOGIN PLAIN"], "235 2.7.0 Authentication successful\r\n");
    client.sign_in("me@icloud.com", "abcd-efgh").unwrap();
    assert_eq!(sent(&client), "AUTH PLAIN AG1lQGljbG91ZC5jb20AYWJjZC1lZmdo\r\n");
}

#[test]
fn sign_in_uses_login_where_plain_isnt_offered() {
    let mut client = client(&["AUTH=LOGIN"], "334 VXNlcm5hbWU6\r\n334 UGFzc3dvcmQ6\r\n235 OK\r\n");
    client.sign_in("me", "pw").unwrap();
    assert_eq!(sent(&client), "AUTH LOGIN\r\nbWU=\r\ncHc=\r\n");
}

#[test]
fn sign_in_needs_a_way_to_take_a_password() {
    let mut client = client(&["AUTH XOAUTH2 GSSAPI"], "");
    assert!(matches!(client.sign_in("me", "pw"), Err(Error::Unsupported(_))));
    assert_eq!(sent(&client), "", "the password never went");
}

#[test]
fn wrong_credentials_are_refused_with_their_code() {
    let mut client = client(&["AUTH PLAIN"], "535 5.7.8 Authentication credentials invalid\r\n");
    let Err(Error::Refused(reply)) = client.sign_in("me", "pw") else { panic!("refused") };
    assert!(reply.refuses_sign_in());
}

#[test]
fn quitting_minds_neither_answer_nor_silence() {
    client(&[], "221 Bye\r\n").quit();
    client(&[], "").quit();
    let quitting = client(&[], "221 Bye\r\n");
    let waits = std::sync::Arc::clone(&quitting.connection().waits);
    quitting.quit();
    let waited = waits.lock().unwrap().first().copied().flatten();
    assert!(waited.is_some_and(|limit| limit.as_secs() <= 5), "the message went: {waited:?} is long enough for a bye");
}
