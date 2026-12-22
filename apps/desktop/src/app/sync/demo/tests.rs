//! The demo server's sample mail, as a demo account's first sync and its downloads find it.

use std::collections::HashSet;

use jiff::tz::TimeZone;
use ore_calendar::{Invitation, Method};
use ore_core::{Account, AccountId, Address, Header, MailboxRole, Progress, Provider, SyncScope, SyncState};
use ore_mime::message::ParsedMessage;
use ore_sync::Session;
use ore_sync::demo::DemoServer;

use super::{FIRST_READ, SAMPLES, SPRINT_REVIEW, SPRINT_REVIEW_AT, account, server};

/// A server for `owner`, and all it holds: its newest mail as a first sync reads it, then the rest
/// as it is read back to the first.
fn listed(owner: &Account) -> (DemoServer, Vec<Header>) {
    let server = server(owner);
    let mut session = server.session();
    let mut read = session.sync(&SyncScope::Account, &SyncState::default()).unwrap();
    assert!(!read.more(), "one change set holds the newest");
    assert_eq!(read.upserts.len(), FIRST_READ, "the newest alone");
    let mut headers = Vec::new();
    loop {
        headers.append(&mut read.upserts);
        if read.reached_end {
            return (server, headers);
        }
        let progress = Progress { cursor: read.cursor.clone(), ..Progress::default() };
        read = session.older(&SyncScope::Account, &SyncState { progress, ..SyncState::default() }).unwrap();
    }
}

fn titled<'h>(headers: &'h [Header], subject: &str) -> Vec<&'h Header> {
    let mut found: Vec<&Header> = headers.iter().filter(|header| header.subject == subject).collect();
    found.sort_by_key(|header| header.received);
    found
}

/// What the list shows of each message is what it says once downloaded, so the store never takes
/// a download for another message, and every file it lists comes with it.
#[test]
fn each_sample_is_listed_as_it_downloads() {
    let (server, headers) = listed(&account());
    assert_eq!(headers.len(), SAMPLES.len());
    let mut session = server.session();
    for header in &headers {
        let source = session.source(&header.reference).unwrap();
        let content = ParsedMessage::parse(&source).content();
        assert_eq!(
            (&content.preview, content.attachments.as_slice()),
            (&header.preview, header.attachments.listed()),
            "{}",
            header.subject
        );
        assert!(!content.body.plain.is_empty(), "{} says something", header.subject);
        let files: Vec<&str> = content.files.iter().map(|file| file.part.as_str()).collect();
        let listed: Vec<&str> = header.attachments.listed().iter().map(|file| file.part.as_str()).collect();
        assert_eq!(files, listed, "{}", header.subject);
    }
    let ids: HashSet<_> = headers.iter().map(|header| header.message_id.clone()).collect();
    assert_eq!(ids.len(), headers.len(), "each message is its own");
}

/// Each sample is filed where the server lists a mailbox, and the server lists one for each role
/// a mail client looks for.
#[test]
fn every_sample_is_filed_in_a_mailbox_its_server_lists() {
    let (server, headers) = listed(&account());
    let mailboxes = server.session().mailboxes().unwrap();
    for header in &headers {
        assert!(header.mailboxes.iter().all(|filed| mailboxes.iter().any(|listed| listed.id == *filed)));
    }
    let roles = [MailboxRole::Inbox, MailboxRole::Drafts, MailboxRole::Sent, MailboxRole::Archive];
    let roles = roles.into_iter().chain([MailboxRole::Junk, MailboxRole::Trash]);
    for role in roles {
        assert_eq!(mailboxes.iter().filter(|mailbox| mailbox.role == role).count(), 1, "{role:?}");
    }
    let nested: Vec<&[String]> =
        mailboxes.iter().map(|mailbox| mailbox.path.as_slice()).filter(|path| path.len() > 1).collect();
    assert_eq!(nested, [["Projects".to_owned(), "Ore".to_owned()]]);
}

/// An answer names the message it answers and the conversation before it, so the reader shows
/// them together.
#[test]
fn answers_continue_the_conversation_they_answer() {
    let (_, headers) = listed(&account());
    let [kickoff] = titled(&headers, "Kickoff notes")[..] else { panic!("one kickoff") };
    let [answer, last] = titled(&headers, "Re: Kickoff notes")[..] else { panic!("two answers") };
    let id = |header: &Header| header.message_id.clone().unwrap();
    assert_eq!(answer.in_reply_to, kickoff.message_id);
    assert_eq!(answer.references, [id(kickoff)]);
    assert_eq!(last.in_reply_to, answer.message_id);
    assert_eq!(last.references, [id(kickoff), id(answer)]);
}

/// The mail is to and from whoever owns the account the server is for.
#[test]
fn the_mail_is_to_and_from_the_accounts_owner() {
    let owner = Account::new(AccountId(9), Provider::Demo, "pat@demo.example", "Pat");
    let (_, headers) = listed(&owner);
    let me = Address::new("Pat", "pat@demo.example");
    let [mine] = titled(&headers, "Reader mock-ups")[..] else { panic!("one sent") };
    assert_eq!(mine.from, me);
    let [coffee] = titled(&headers, "Coffee next week?")[..] else { panic!("one asked") };
    assert_eq!(coffee.to, [me]);
}

#[test]
fn the_invitation_to_the_sprint_review_is_to_the_event_on_the_accounts_calendar() {
    let review = SAMPLES.iter().find(|sample| sample.key == "review").expect("the sample");
    let [file] = review.files else { panic!("one calendar file") };
    let invitation = Invitation::read(file.data, &TimeZone::UTC).expect("it reads");
    assert_eq!((invitation.method, invitation.uid.as_str()), (Method::Request, SPRINT_REVIEW));
    assert_eq!(invitation.time.window(&TimeZone::UTC).start, SPRINT_REVIEW_AT, "the time its copy is at");
}
