use super::Client;
use crate::Error;
use crate::command::Command;
use crate::response::{Code, Condition, Data, State};
use crate::testing::{Wire, client, sent};

/// The server's goodbye, as read.
fn bye(code: Option<Code>, text: &str) -> State {
    State { condition: Condition::Bye, code, text: text.into() }
}

#[test]
fn a_greeting_may_say_what_the_server_offers() {
    let client = client("STARTTLS LITERAL+", "");
    assert!(client.offers("STARTTLS") && client.offers("literal+"));
    assert!(!client.offers("MOVE"));
    assert_eq!(sent(&client), "", "nothing is asked of a server that said");
}

#[test]
fn a_server_that_turns_ore_away_says_why() {
    let error = Client::greet(Wire::new("* BYE [UNAVAILABLE] Too many connections\r\n")).err();
    assert_eq!(error, Some(Error::LetGo(bye(Some(Code::Unavailable), "Too many connections"))));
}

#[test]
fn a_greeting_that_signs_ore_in_already_isnt_trusted() {
    assert!(matches!(Client::greet(Wire::new("* PREAUTH welcome\r\n")), Err(Error::Unsupported(_))));
}

#[test]
fn a_server_that_says_nothing_first_is_garbled() {
    assert!(matches!(Client::greet(Wire::new("+ hello\r\n")), Err(Error::Garbled(_))));
    assert!(matches!(Client::greet(Wire::new("")), Err(Error::Closed(_))));
}

#[test]
fn what_the_server_offers_is_asked_once() {
    let mut client =
        match Client::greet(Wire::new("* OK ready\r\n* CAPABILITY IMAP4rev1 MOVE\r\na1 OK CAPABILITY completed\r\n")) {
            Ok(client) => client,
            Err(error) => panic!("greeted: {error}"),
        };
    assert_eq!(client.capabilities().unwrap(), ["IMAP4rev1", "MOVE"]);
    assert_eq!(client.capabilities().unwrap(), ["IMAP4rev1", "MOVE"]);
    assert_eq!(sent(&client), "a1 CAPABILITY\r\n");
}

#[test]
fn a_command_gathers_the_data_that_came_before_its_outcome() {
    let mut client = client("", "* 3 EXISTS\r\n* 1 EXPUNGE\r\na1 OK NOOP done\r\n");
    assert_eq!(client.noop().unwrap(), [Data::Exists(3), Data::Expunge(1)]);
    assert_eq!(sent(&client), "a1 NOOP\r\n");
}

#[test]
fn each_command_has_a_tag_of_its_own() {
    let mut client = client("", "a1 OK\r\na2 OK\r\n");
    client.noop().unwrap();
    client.noop().unwrap();
    assert_eq!(sent(&client), "a1 NOOP\r\na2 NOOP\r\n");
}

#[test]
fn no_is_refused_and_bad_rejected() {
    let mut client = client("", "a1 NO [UNAVAILABLE] Later\r\na2 BAD Unknown command\r\n");
    let refused = State { condition: Condition::No, code: Some(Code::Unavailable), text: "Later".into() };
    assert_eq!(client.noop(), Err(Error::Refused(refused)));
    assert!(matches!(client.noop(), Err(Error::Rejected(State { condition: Condition::Bad, .. }))));
}

#[test]
fn an_outcome_for_a_command_never_sent_is_garbled() {
    let mut client = client("", "a9 OK\r\n");
    assert!(matches!(client.noop(), Err(Error::Garbled(_))));
}

#[test]
fn a_server_that_says_bye_then_closes_says_why() {
    let mut client = client("", "* BYE Shutting down\r\n");
    assert_eq!(client.noop(), Err(Error::LetGo(bye(None, "Shutting down"))));
}

#[test]
fn a_command_refused_after_a_goodbye_was_refused_because_the_server_lets_go() {
    let mut client = client("", "* BYE Temporary System Error\r\na1 NO System Error (Failure)\r\n");
    assert_eq!(client.noop(), Err(Error::LetGo(bye(None, "Temporary System Error"))));
}

#[test]
fn who_signs_in_turned_down_with_a_goodbye_was_turned_down_all_the_same() {
    let said = "* BYE Too many tries\r\na1 NO [AUTHENTICATIONFAILED] Invalid credentials\r\n";
    let mut client = client("AUTH=PLAIN SASL-IR", said);
    assert!(matches!(client.sign_in("me", "pw"), Err(Error::Refused(State { code: Some(Code::SignInRefused), .. }))));
}

#[test]
fn a_code_with_an_address_in_it_is_read_past() {
    let said = "a1 NO [WEBALERT https://accounts.google.com/signin/continue?sarp=1&scc=1&plt=AKgn%7E_-] Web login \
                required. (Failure)\r\n";
    let refused = client("AUTH=PLAIN SASL-IR", said).sign_in("me", "pw");
    let Err(Error::Refused(state)) = refused else { panic!("refused: {refused:?}") };
    assert_eq!(
        (state.code, state.text.as_str()),
        (Some(Code::Other("WEBALERT".into())), "Web login required. (Failure)")
    );
}

#[test]
fn a_server_that_closes_mid_command_is_closed() {
    let mut client = client("", "* 3 EXISTS\r\n");
    assert_eq!(client.noop(), Err(Error::Closed("The server closed the connection.".into())));
}

#[test]
fn what_the_server_offers_is_kept_from_wherever_it_says() {
    let mut client = client("", "* CAPABILITY IMAP4rev1 IDLE\r\na1 OK\r\na2 OK [CAPABILITY IMAP4rev1 MOVE] done\r\n");
    client.noop().unwrap();
    assert!(client.offers("IDLE"));
    client.noop().unwrap();
    assert!(client.offers("MOVE") && !client.offers("IDLE"));
}

#[test]
fn a_server_that_takes_it_is_told_the_program_whatever_it_makes_of_that() {
    let mut told = client("ID", "* ID (\"name\" \"Dovecot\")\r\na1 OK Done\r\na2 BAD What?\r\n");
    told.identify("Ore", "1.2.3").unwrap();
    told.identify("Ore", "1.2.3").unwrap();
    let said = "ID (\"name\" \"Ore\" \"version\" \"1.2.3\" \"vendor\" \"Ore\")\r\n";
    assert_eq!(sent(&told), format!("a1 {said}a2 {said}"));

    let mut untold = client("IDLE", "");
    untold.identify("Ore", "1.2.3").unwrap();
    assert_eq!(sent(&untold), "");
}

#[test]
fn a_literal_waits_for_the_server_to_be_ready() {
    let mut client = client("", "+ go ahead\r\na1 OK\r\n");
    client.run(&Command::new("X").literal(b"abc").arg("y")).unwrap();
    assert_eq!(sent(&client), "a1 X {3}\r\nabc y\r\n");
}

#[test]
fn a_server_that_takes_literals_unasked_isnt_waited_for() {
    let mut client = client("LITERAL+", "a1 OK\r\n");
    client.run(&Command::new("X").literal(b"abc")).unwrap();
    assert_eq!(sent(&client), "a1 X {3+}\r\nabc\r\n");
}

#[test]
fn a_big_literal_waits_whatever_the_server_takes_unasked() {
    let big = vec![b'x'; 4097];
    for offered in ["LITERAL+", "LITERAL-"] {
        let mut client = client(offered, "+\r\na1 OK\r\na2 OK\r\na3 NO [OVERQUOTA] Mailbox full\r\n");
        client.run(&Command::new("X").literal(&big)).unwrap();
        client.run(&Command::new("Y").literal(&big[1..])).unwrap();
        client.run(&Command::new("Z").literal(&big)).unwrap_err();
        let sent = sent(&client);
        assert!(sent.starts_with("a1 X {4097}\r\nxxx"), "{offered}: a big literal waits");
        assert!(sent.contains("a2 Y {4096+}\r\nxxx"), "{offered}: a small one goes at once");
        assert!(sent.ends_with("a3 Z {4097}\r\n"), "{offered}: one the server won't have never goes");
    }
}

#[test]
fn a_command_refused_before_its_literal_goes_no_further() {
    let mut client = client("", "a1 NO [OVERQUOTA] Mailbox full\r\n");
    let refused = client.run(&Command::new("APPEND").string(b"Drafts").literal(b"message"));
    assert!(matches!(refused, Err(Error::Refused(State { code: Some(Code::OverQuota), .. }))));
    assert_eq!(sent(&client), "a1 APPEND \"Drafts\" {7}\r\n", "the message never went");
}

#[test]
fn a_go_ahead_for_nothing_is_garbled() {
    let mut client = client("", "+ more?\r\n");
    assert!(matches!(client.noop(), Err(Error::Garbled(_))));
}

#[test]
fn sign_in_uses_plain_with_its_response_on_the_line_where_the_server_takes_it() {
    let mut client = client("AUTH=PLAIN SASL-IR", "a1 OK Welcome\r\n");
    client.sign_in("me@icloud.com", "abcd-efgh").unwrap();
    assert_eq!(sent(&client), "a1 AUTHENTICATE PLAIN AG1lQGljbG91ZC5jb20AYWJjZC1lZmdo\r\n");
}

#[test]
fn what_a_server_offers_is_asked_again_once_signed_in_though_it_said() {
    let script = "a1 OK [CAPABILITY IMAP4rev1] Welcome\r\n* CAPABILITY IMAP4rev1 UIDPLUS\r\na2 OK\r\n";
    let mut client = client("AUTH=PLAIN SASL-IR", script);
    client.sign_in("me", "pw").unwrap();
    assert_eq!(client.capabilities().unwrap(), ["IMAP4rev1", "UIDPLUS"]);
}

#[test]
fn sign_in_uses_plain_in_two_steps_where_the_server_asks() {
    let mut client = client("AUTH=PLAIN", "+ \r\na1 OK Welcome\r\n");
    client.sign_in("me", "pw").unwrap();
    assert_eq!(sent(&client), "a1 AUTHENTICATE PLAIN\r\nAG1lAHB3\r\n");
}

#[test]
fn sign_in_uses_login_where_the_server_offers_no_plain() {
    let mut client = client("", "a1 OK Logged in\r\n* CAPABILITY IMAP4rev1 UIDPLUS\r\na2 OK\r\n");
    client.sign_in("me", "p\"w").unwrap();
    assert_eq!(client.capabilities().unwrap(), ["IMAP4rev1", "UIDPLUS"], "asked again after signing in");
    assert_eq!(sent(&client), "a1 LOGIN \"me\" \"p\\\"w\"\r\na2 CAPABILITY\r\n");
}

#[test]
fn a_server_that_takes_no_password_is_unsupported() {
    let mut client = client("LOGINDISABLED AUTH=GSSAPI", "");
    assert!(matches!(client.sign_in("me", "pw"), Err(Error::Unsupported(_))));
    assert_eq!(sent(&client), "", "the password never went");
}

#[test]
fn wrong_credentials_are_refused_with_their_code() {
    let mut client = client("AUTH=PLAIN SASL-IR", "a1 NO [AUTHENTICATIONFAILED] Invalid credentials\r\n");
    assert!(matches!(client.sign_in("me", "pw"), Err(Error::Refused(State { code: Some(Code::SignInRefused), .. }))));
}

#[test]
fn starttls_gives_the_connection_back_to_be_made_private() {
    let client = client("STARTTLS", "a1 OK Begin TLS negotiation now\r\n");
    let wire = match client.start_tls() {
        Ok(wire) => wire,
        Err(error) => panic!("the server agreed: {error}"),
    };
    assert_eq!(wire.sent(), "a1 STARTTLS\r\n");
}

#[test]
fn starttls_refuses_what_came_before_privacy() {
    let client = client("STARTTLS", "a1 OK Begin TLS\r\n* CAPABILITY injected\r\n");
    assert!(matches!(client.start_tls(), Err(Error::Garbled(_))));
}

#[test]
fn starttls_needs_a_server_that_offers_it() {
    assert!(matches!(client("", "").start_tls(), Err(Error::Unsupported(_))));
}

#[test]
fn after_starttls_what_the_server_offers_is_asked_anew() {
    let mut client = Client::after_start_tls(Wire::new("* CAPABILITY IMAP4rev1 AUTH=PLAIN\r\na1 OK\r\n"));
    assert!(!client.offers("AUTH=PLAIN"));
    client.capabilities().unwrap();
    assert!(client.offers("AUTH=PLAIN"));
}

#[test]
fn logging_out_minds_neither_bye_nor_silence() {
    let client = client("", "* BYE Logging out\r\na1 OK LOGOUT completed\r\n");
    client.log_out();
    client_without_answer().log_out();
}

fn client_without_answer() -> Client<Wire> {
    client("", "")
}

#[test]
fn errors_read_as_sentences() {
    let state = |text: &str| State { condition: Condition::No, code: None, text: text.into() };
    assert_eq!(Error::Refused(state("Mailbox is full")).to_string(), "The server said: Mailbox is full");
    assert_eq!(Error::Rejected(state("")).to_string(), "The server refused without saying why.");
    assert_eq!(Error::LetGo(bye(None, "Shutting down")).to_string(), "The server closed the connection: Shutting down");
    assert_eq!(Error::LetGo(bye(None, "")).to_string(), "The server closed the connection.");
    assert_eq!(
        Error::Closed("The server took too long to answer.".into()).to_string(),
        "The server took too long to answer."
    );
    assert_eq!(
        Error::Garbled("Looked for x.".into()).to_string(),
        "The server’s answer didn’t make sense. Looked for x."
    );
    assert_eq!(Error::TooLarge.to_string(), "The server’s answer was too large to read.");
}
