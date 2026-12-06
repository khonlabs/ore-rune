use ore_core::adding::{Entered, Kind, NotSignedIn, Trial, read};
use ore_core::{MailStore, Protocol, ServerError};
use ore_keychain::Secret;

use super::check;
use crate::Credentials;
use crate::imap::testing::{PASSWORD, TestServer};
use crate::smtp::testing::TestSmtp;

const EMAIL: &str = "ploy@icloud.com";

/// What adding the iCloud account `EMAIL` tries: IMAP as `ploy` then as the whole address, SMTP
/// the other way round.
fn trial() -> Trial {
    let entered = Entered { email: EMAIL.to_owned(), password: PASSWORD.to_owned(), ..Entered::new(Kind::Icloud) };
    read(&entered, &MailStore::new()).unwrap()
}

/// An IMAP server and an SMTP server taking `PASSWORD`, signing in only `imap` and `smtp`.
fn servers(imap: &str, smtp: &str) -> (TestServer, TestSmtp) {
    let (imap_server, smtp_server) = (TestServer::new(), TestSmtp::new(PASSWORD));
    imap_server.take_username(imap);
    smtp_server.take_username(smtp);
    (imap_server, smtp_server)
}

/// Signs in to `trial` on `imap` and `smtp` with `password`.
fn sign_in(
    trial: &Trial,
    (imap, smtp): &(TestServer, TestSmtp),
    password: &str,
) -> Result<ore_core::Servers, NotSignedIn> {
    let credentials = Credentials::given(Secret::new(password));
    check(
        trial,
        |server| imap.dial_as(&server.username, credentials.clone()),
        |server| smtp.submission_as(&server.username, credentials.clone()),
    )
}

#[test]
fn each_server_keeps_the_first_username_it_takes_and_is_left_politely() {
    let trial = trial();
    let reached = servers("ploy", EMAIL);
    let servers = sign_in(&trial, &reached, PASSWORD).unwrap();

    assert_eq!((servers.imap.username.as_str(), servers.smtp.username.as_str()), ("ploy", EMAIL));
    assert_eq!((servers.imap.host.as_str(), servers.smtp.host.as_str()), ("imap.mail.me.com", "smtp.mail.me.com"));
    let (imap, smtp) = &reached;
    assert_eq!((imap.connections(), smtp.connections()), (1, 1), "the first username each tried");
    assert_eq!(imap.take_commands().last().map(String::as_str), Some("LOGOUT"));
    assert_eq!(smtp.commands().last().map(String::as_str), Some("QUIT"));
}

#[test]
fn a_username_turned_down_is_followed_by_the_next() {
    let trial = trial();
    let reached = servers(EMAIL, "ploy");
    let servers = sign_in(&trial, &reached, PASSWORD).unwrap();

    assert_eq!((servers.imap.username.as_str(), servers.smtp.username.as_str()), (EMAIL, "ploy"));
    let (imap, smtp) = &reached;
    assert_eq!((imap.connections(), smtp.connections()), (2, 2));
}

#[test]
fn a_password_every_username_is_turned_down_with_says_which_server_turned_it_down() {
    let trial = trial();
    let reached = servers("ploy", EMAIL);
    let not = sign_in(&trial, &reached, "my Apple Account password").unwrap_err();
    assert_eq!(not.protocol, Protocol::Imap);
    assert!(matches!(not.error, ServerError::SignInRefused(_)), "{:?}", not.error);
    let (imap, smtp) = &reached;
    assert_eq!((imap.connections(), smtp.connections()), (2, 0), "SMTP isn't asked once IMAP said no");

    let (_, smtp) = &reached;
    smtp.take_username("someone else");
    let not = sign_in(&trial, &reached, PASSWORD).unwrap_err();
    assert_eq!(not.protocol, Protocol::Smtp);
    assert!(matches!(not.error, ServerError::SignInRefused(_)), "{:?}", not.error);
}

#[test]
fn a_server_out_of_reach_ends_the_trial_without_trying_another_username() {
    let trial = trial();
    let reached = servers(EMAIL, EMAIL);
    let (imap, _) = &reached;
    imap.hang_up();
    let not = sign_in(&trial, &reached, PASSWORD).unwrap_err();
    assert_eq!(not.protocol, Protocol::Imap);
    assert!(matches!(not.error, ServerError::Unavailable(_)), "{:?}", not.error);
    assert_eq!(imap.connections(), 1);
}
