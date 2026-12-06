use std::collections::HashSet;

use ore_core::{
    AccountId, Address, Call, Change, Flags, Header, MailboxRole, Progress, Refile, RemoteMailbox, RemoteMailboxId,
    RemoteRef, ServerError, SyncCursor, SyncScope, SyncState, Timestamp, Work,
};

use super::DemoServer;
use crate::{Session, Synced};

pub(crate) fn name(remote: &str) -> RemoteMailboxId {
    RemoteMailboxId::new(remote)
}

pub(crate) fn reference(remote: &str) -> RemoteRef {
    RemoteRef::new(remote)
}

/// The folders the server lists.
pub(crate) fn listing() -> Vec<RemoteMailbox> {
    vec![
        RemoteMailbox::new(name("INBOX"), MailboxRole::Inbox, "INBOX"),
        RemoteMailbox::new(name("Archive"), MailboxRole::Archive, "Archive"),
        RemoteMailbox::new(name("Trash"), MailboxRole::Trash, "Trash"),
        RemoteMailbox::new(name("Projects"), MailboxRole::Custom, "Projects"),
    ]
}

/// A message the server calls `remote`, unread in `mailbox`, which came `seconds` in.
pub(crate) fn header(remote: &str, mailbox: &str, seconds: i64) -> Header {
    Header {
        reference: reference(remote),
        mailboxes: vec![name(mailbox)],
        from: Address::new("Ploy", "ploy@example.com"),
        to: vec![Address::new("Me", "me@demo.example")],
        cc: Vec::new(),
        bcc: Vec::new(),
        reply_to: Vec::new(),
        subject: format!("About {remote}"),
        preview: String::new(),
        received: Timestamp::from_second(1_796_428_800 + seconds).unwrap(),
        flags: Flags::empty(),
        message_id: Some(format!("<{remote}@example.com>")),
        in_reply_to: None,
        references: Vec::new(),
        thread_hint: None,
        attachments: Vec::new(),
    }
}

/// A server holding m1, m2 and m3 in INBOX, giving two messages a change set.
pub(crate) fn server() -> DemoServer {
    let server = DemoServer::new(listing()).batches_of(2);
    for (at, remote) in ["m1", "m2", "m3"].into_iter().enumerate() {
        server.put(header(remote, "INBOX", at as i64));
    }
    server
}

/// How far a scope was read, and what it holds here.
fn read(cursor: &str, known: &[&str]) -> SyncState {
    SyncState {
        progress: Progress { cursor: Some(SyncCursor::new(cursor)), reached_end: true },
        known: known.iter().map(|remote| reference(remote)).collect(),
    }
}

fn names(synced: &Synced) -> Vec<&str> {
    synced.changes.upserts.iter().map(|header| header.reference.as_str()).collect()
}

fn call(work: Work, references: &[&str]) -> Call {
    Call { account: AccountId(1), work, references: references.iter().map(|r| reference(r)).collect(), tries: 1 }
}

fn read_and_archive() -> Work {
    Work::Change(Change { set: Flags::SEEN, clear: Flags::empty(), refile: Some(Refile::To(vec![name("Archive")])) })
}

#[test]
fn a_first_sync_reads_every_message_a_batch_at_a_time() {
    let mut session = server().session();
    let first = session.sync(&SyncScope::Account, &SyncState::default()).unwrap();
    assert_eq!(names(&first), ["m1", "m2"]);
    assert!(first.more);
    assert_eq!(first.changes.cursor, Some(SyncCursor::new("2")));
    assert!(!first.changes.reached_end && first.changes.vanished.is_empty());

    let rest = session.sync(&SyncScope::Account, &read("2", &["m1", "m2"])).unwrap();
    assert_eq!(names(&rest), ["m3"]);
    assert!(!rest.more);
    assert_eq!(rest.changes.cursor, Some(SyncCursor::new("3")));
    assert!(rest.changes.reached_end, "everything there is has been read");

    let nothing = session.sync(&SyncScope::Account, &read("3", &["m1", "m2", "m3"])).unwrap();
    assert!(names(&nothing).is_empty() && !nothing.more);
    assert_eq!(nothing.changes.cursor, None, "the cursor stays where it is");
}

#[test]
fn what_changes_on_the_server_comes_once_from_the_cursor_on() {
    let server = server();
    let mut session = server.session();
    let flag = Change { set: Flags::FLAGGED, clear: Flags::empty(), refile: None };
    server.change(&reference("m1"), &flag);
    server.change(&reference("gone"), &flag);
    let changed = session.sync(&SyncScope::Account, &read("3", &["m1", "m2", "m3"])).unwrap();
    assert_eq!(names(&changed), ["m1"]);
    assert_eq!(changed.changes.upserts[0].flags, Flags::FLAGGED);
    assert_eq!(changed.changes.cursor, Some(SyncCursor::new("4")));

    server.delete(&reference("m2"));
    server.put(header("m4", "Projects", 9));
    let state = read("4", &["m1", "m2", "m3"]);
    let after = session.sync(&SyncScope::Account, &state).unwrap();
    assert_eq!(names(&after), ["m4"]);
    assert_eq!(after.changes.vanished, [reference("m2")]);
    assert_eq!(after.changes.cursor, Some(SyncCursor::new("6")), "past the deletion too");
}

#[test]
fn a_cursor_the_server_never_gave_reads_the_scope_anew() {
    let mut session = server().batches_of(10).session();
    let synced = session.sync(&SyncScope::Account, &read("99", &["m1", "old"])).unwrap();
    assert!(synced.changes.reset);
    assert_eq!(names(&synced), ["m1", "m2", "m3"]);
    assert_eq!(synced.changes.vanished, [reference("old")]);
    assert_eq!(synced.changes.cursor, Some(SyncCursor::new("3")));
}

#[test]
fn a_scope_or_cursor_not_its_own_is_refused() {
    let mut session = server().session();
    let inbox = SyncScope::Mailbox(name("INBOX"));
    assert!(matches!(session.sync(&inbox, &SyncState::default()), Err(ServerError::Refused(_))));
    assert!(matches!(session.sync(&SyncScope::Account, &read("x", &[])), Err(ServerError::Garbled(_))));
}

#[test]
fn what_it_is_asked_it_does_to_each_message_it_has() {
    let server = server();
    let mut session = server.session();
    assert_eq!(session.perform(&call(read_and_archive(), &["m1", "gone"])), Ok(Vec::new()));
    let archived = server.message(&reference("m1")).unwrap();
    assert_eq!((archived.mailboxes, archived.flags), (vec![name("Archive")], Flags::SEEN));

    let labels = Refile::Labels { add: vec![name("Projects")], remove: vec![name("INBOX")] };
    let relabel = Work::Change(Change { set: Flags::empty(), clear: Flags::empty(), refile: Some(labels) });
    session.perform(&call(relabel, &["m2"])).unwrap();
    assert_eq!(server.message(&reference("m2")).unwrap().mailboxes, [name("Projects")]);

    session.perform(&call(Work::DeleteForever, &["m3"])).unwrap();
    assert_eq!(server.message(&reference("m3")), None);
}

#[test]
fn it_refuses_a_mailbox_it_doesnt_list_and_a_message_it_protects() {
    let server = server();
    let mut session = server.session();
    let elsewhere = Work::Change(Change {
        set: Flags::empty(),
        clear: Flags::empty(),
        refile: Some(Refile::To(vec![name("Nowhere")])),
    });
    assert!(matches!(session.perform(&call(elsewhere, &["m1"])), Err(ServerError::Refused(_))));

    server.protect(reference("m2"));
    assert!(matches!(session.perform(&call(read_and_archive(), &["m1", "m2"])), Err(ServerError::Refused(_))));
    assert!(matches!(session.perform(&call(Work::DeleteForever, &["m2"])), Err(ServerError::Refused(_))));
    assert_eq!(server.message(&reference("m1")).unwrap().flags, Flags::empty(), "nothing done of a refused call");
    assert!(server.message(&reference("m2")).is_some());
}

#[test]
fn it_reads_messages_again_whatever_was_read() {
    let mut session = server().session();
    let changes = session.refetch(&[reference("m2"), reference("gone")]).unwrap();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].upserts, [header("m2", "INBOX", 1)]);
    assert_eq!(changes[0].vanished, [reference("gone")]);
    assert_eq!(changes[0].cursor, None);
}

#[test]
fn while_failing_every_call_meets_the_failure_and_is_counted() {
    let server = server();
    let mut session = server.session();
    let offline = ServerError::Unavailable("No connection.".to_owned());
    server.fail_with(Some(offline.clone()));
    assert_eq!(session.mailboxes(), Err(offline.clone()));
    assert_eq!(session.sync(&SyncScope::Account, &SyncState::default()), Err(offline.clone()));
    assert_eq!(session.perform(&call(Work::DeleteForever, &["m1"])), Err(offline.clone()));
    assert_eq!(session.refetch(&[reference("m1")]), Err(offline));
    assert!(server.message(&reference("m1")).is_some());
    assert_eq!(server.calls(), 4);

    server.fail_with(None);
    assert_eq!(session.mailboxes(), Ok(listing()));
    assert_eq!(session.scopes(&listing()), [SyncScope::Account]);
    assert_eq!(server.calls(), 5);
}

#[test]
fn a_message_put_again_under_its_name_takes_the_old_ones_place() {
    let server = server();
    server.put(Header { subject: "Another".to_owned(), ..header("m1", "INBOX", 0) });
    let mut session = server.batches_of(10).session();
    let synced = session.sync(&SyncScope::Account, &read("3", &["m1", "m2", "m3"])).unwrap();
    assert_eq!(names(&synced), ["m1"]);
    assert_eq!(synced.changes.upserts[0].subject, "Another");
    let all = session.sync(&SyncScope::Account, &SyncState { progress: Progress::default(), known: HashSet::new() });
    assert_eq!(names(&all.unwrap()), ["m2", "m3", "m1"], "oldest change first");
}

#[test]
fn it_gives_each_message_whole_as_it_was_put_until_it_is_deleted() {
    let server = server();
    server.put_whole(header("m4", "INBOX", 4), b"Subject: About m4\r\n\r\nHello.\r\n".as_slice());
    let mut session = server.session();

    assert_eq!(session.source(&reference("m4")).unwrap(), b"Subject: About m4\r\n\r\nHello.\r\n");
    assert_eq!(session.source(&reference("m1")).unwrap(), b"", "put without a source");

    session.perform(&call(read_and_archive(), &["m4"])).unwrap();
    assert_eq!(session.source(&reference("m4")).unwrap(), b"Subject: About m4\r\n\r\nHello.\r\n", "filed elsewhere");

    server.delete(&reference("m4"));
    assert!(matches!(session.source(&reference("m4")), Err(ServerError::Refused(_))));
}
