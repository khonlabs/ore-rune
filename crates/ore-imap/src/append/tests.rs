use jiff::Timestamp;
use ore_net::stream::MESSAGE_TIMEOUT;

use super::{Appended, internal_date};
use crate::Error;
use crate::testing::{QUIET, client, sent};

#[test]
fn append_files_a_message_flagged_and_dated() {
    let mut client = client("LITERAL+ UIDPLUS", "a1 OK [APPENDUID 38505 3955] APPEND completed\r\n");
    let date: Timestamp = "2026-02-07T03:04:05Z".parse().unwrap();
    let appended = client.append(b"Drafts", &["\\Draft", "\\Seen"], Some(date), b"Subject: x\r\n\r\nHi").unwrap();
    assert_eq!(
        sent(&client),
        "a1 APPEND \"Drafts\" (\\Draft \\Seen) \" 7-Feb-2026 03:04:05 +0000\" {16+}\r\nSubject: x\r\n\r\nHi\r\n"
    );
    assert_eq!(appended, Some(Appended { validity: 38505, uid: 3955 }));
}

#[test]
fn append_without_flags_or_date() {
    let mut client = client("", "+ Ready\r\na1 OK APPEND completed\r\n");
    assert_eq!(client.append(b"Sent", &[], None, b"x").unwrap(), None);
    assert_eq!(sent(&client), "a1 APPEND \"Sent\" {1}\r\nx\r\n");
}

#[test]
fn internal_dates_pad_their_day_with_a_space() {
    assert_eq!(internal_date("2026-12-25T23:59:59Z".parse().unwrap()), "25-Dec-2026 23:59:59 +0000");
    assert_eq!(internal_date("2026-01-01T00:00:00Z".parse().unwrap()), " 1-Jan-2026 00:00:00 +0000");
}

/// A server that takes a while to file tens of megabytes is waited for as an SMTP server is, once
/// it has them all, and no longer than usual before or after.
#[test]
fn a_large_message_is_given_the_time_to_be_filed() {
    let mut client = client("", "+ Ready\r\na1 OK APPEND completed\r\na2 OK\r\n");
    client.append(b"Sent", &[], None, &vec![b'x'; 1 << 20]).unwrap();
    assert_eq!(client.connection().waits(), [Some(MESSAGE_TIMEOUT), None]);

    // One that never says it is ready isn't handed it, nor waited for longer.
    let mut client = crate::testing::client("", &QUIET.to_string());
    assert!(matches!(client.append(b"Sent", &[], None, b"x"), Err(Error::Closed(_))));
    assert_eq!(client.connection().waits(), []);

    // One that would rather not have it says so first.
    let mut client = crate::testing::client("", "a1 NO [OVERQUOTA] Full\r\n");
    assert!(matches!(client.append(b"Sent", &[], None, b"x"), Err(Error::Refused(_))));
    assert_eq!(client.connection().waits(), []);
}

#[test]
fn a_message_larger_than_the_server_takes_never_goes() {
    let mut client = client("APPENDLIMIT=10 LITERAL+", "a1 OK APPEND completed\r\n");
    let too_large = client.append(b"Sent", &[], None, b"01234567890");
    assert_eq!(too_large, Err(Error::MessageTooLarge { size: 11, limit: 10 }));
    assert_eq!(sent(&client), "");
    client.append(b"Sent", &[], None, b"0123456789").unwrap();
    assert_eq!(sent(&client), "a1 APPEND \"Sent\" {10+}\r\n0123456789\r\n");
}

/// Without a limit of its own beside it, APPENDLIMIT says each mailbox has one (RFC 7889 §3).
#[test]
fn a_server_with_a_limit_for_each_mailbox_is_asked_for_it() {
    let status = "* STATUS \"Sent Mail\" (APPENDLIMIT 10)\r\na1 OK STATUS completed\r\n";
    let mut client = client("APPENDLIMIT LITERAL+", status);
    let too_large = client.append(b"Sent Mail", &[], None, b"01234567890");
    assert_eq!(too_large, Err(Error::MessageTooLarge { size: 11, limit: 10 }));
    assert_eq!(sent(&client), "a1 STATUS \"Sent Mail\" (APPENDLIMIT)\r\n");

    for status in ["* STATUS Sent (APPENDLIMIT NIL)\r\na1 OK\r\n", "a1 NO No such mailbox\r\n", "a1 BAD What?\r\n"] {
        let mut client = crate::testing::client("APPENDLIMIT LITERAL+", &format!("{status}a2 OK\r\n"));
        client.append(b"Sent", &[], None, b"01234567890").unwrap();
        assert!(sent(&client).ends_with("a2 APPEND \"Sent\" {11+}\r\n01234567890\r\n"), "{status}");
    }
}

#[test]
fn a_message_that_never_goes_says_why() {
    let why = |limit| Error::MessageTooLarge { size: 41_000_000, limit }.to_string();
    assert_eq!(why(35_651_584), "The message is 41 MB, more than the 36 MB the server takes.");
    assert_eq!(why(0), "The server keeps no messages it is handed.");
}
