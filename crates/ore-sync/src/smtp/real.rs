//! The real SMTP server on this computer, which `scripts/mail-servers.sh test` starts and runs these
//! against. It hands mail on to the IMAP server beside it, where what came of it is looked at.

use std::thread;
use std::time::Duration;

use ore_core::{Address, OutgoingAttachment, OutgoingMessage, Security, Server, Stamp, Timestamp};
use ore_imap::{Client, FetchItem, UidSet};
use ore_mime::builder::{self, Built, Purpose};
use ore_net::stream::connect_secure;

use super::{SmtpServer, submit};
use crate::SendError;
use crate::imap::testing::keeping;

const PASSWORD: &str = "secret";

/// A message with what a way there spoils most easily: a line that is a dot, one longer than SMTP takes, no
/// line break at its end, words in no ASCII, and a file of every byte.
fn message(to: &str, bcc: &str) -> Built {
    let text = format!(".\n..\nFrom here\nถึงคุณพลอย\n{}", "long ".repeat(400));
    let every_byte: Vec<u8> = (0..=u8::MAX).cycle().take(5_000).collect();
    let message = OutgoingMessage {
        from: Address::new("ธนา", "me@example.com"),
        to: vec![Address::email(to)],
        bcc: vec![Address::email(bcc)],
        subject: "สวัสดี".to_owned(),
        text,
        attachments: vec![OutgoingAttachment {
            name: "ทุก byte.bin".to_owned(),
            mime_type: "application/octet-stream".to_owned(),
            data: every_byte.into(),
        }],
        ..OutgoingMessage::default()
    };
    builder::build(&message, Purpose::Transmission, Stamp { date: Timestamp::UNIX_EPOCH, unique: 7 })
}

/// Sends `message` on the way to the server that `security` says, on `port`.
fn send(message: &Built, port: u16, security: Security) -> Result<(), SendError> {
    let server = Server::new("localhost", port, security, "me");
    submit(&mut SmtpServer::new(server, keeping(Some(PASSWORD))), message)
}

/// Opens the Inbox of `user`.
fn inbox(user: &str) -> Client<ore_net::stream::Secure> {
    let connection = connect_secure("localhost", 10_993).expect("scripts/mail-servers.sh has started it");
    let mut inbox = Client::greet(connection).unwrap();
    inbox.sign_in(user, PASSWORD).unwrap();
    inbox.select(b"INBOX").unwrap();
    inbox
}

fn empties(user: &str) {
    let mut inbox = inbox(user);
    let uids = inbox.uid_search("ALL").unwrap().uids;
    if !uids.is_empty() {
        inbox.uid_expunge(&UidSet::of(uids)).unwrap();
    }
}

/// The messages that came to `user`, waiting for the first a while.
fn came_to(user: &str) -> Vec<Vec<u8>> {
    for _ in 0..50 {
        let mut inbox = inbox(user);
        let uids = inbox.uid_search("ALL").unwrap().uids;
        if uids.is_empty() {
            thread::sleep(Duration::from_millis(200));
            continue;
        }
        let fetched = inbox.uid_fetch(&UidSet::of(uids), "(UID BODY.PEEK[])", None).unwrap();
        let whole = |item: &FetchItem| match item {
            FetchItem::Body { data, .. } => data.clone(),
            _ => None,
        };
        return fetched.iter().filter_map(|fetch| fetch.items.iter().find_map(whole)).collect();
    }
    Vec::new()
}

#[test]
#[ignore = "it needs the servers of scripts/mail-servers.sh"]
fn what_is_sent_comes_to_everyone_once_byte_for_byte_and_names_no_bcc() {
    for (port, security) in [(10_465, Security::Tls), (10_587, Security::StartTls)] {
        let people = ["sent-to", "sent-in-secret"];
        people.iter().for_each(|user| empties(user));
        let message = message("sent-to@example.com", "sent-in-secret@example.com");
        send(&message, port, security).unwrap();
        for user in people {
            let came = came_to(user);
            let [came] = &came[..] else { panic!("{} came to {user} over {security:?}", came.len()) };
            assert!(came.ends_with(&message.bytes()), "{user}: {}", String::from_utf8_lossy(came));
            assert!(!String::from_utf8_lossy(came).contains("sent-in-secret@example.com") || user == people[1]);
        }
    }
}
