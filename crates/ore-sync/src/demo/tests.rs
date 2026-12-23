use ore_core::{
    AccountId, Address, Attachment, Attachments, Call, Change, ChangeSet, DraftId, DraftSave, Flags, Header,
    MailboxRole, MessageId, OutgoingMessage, Progress, Refile, RemoteMailbox, RemoteMailboxId, RemoteRef, ServerError,
    Stamp, SyncCursor, SyncScope, SyncState, Timestamp, Work,
};
use ore_mime::builder::{self, Built, Purpose};
use ore_mime::message::ParsedMessage;

use super::{DemoServer, listed};
use crate::{SendError, Session, Transport};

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
        size: None,
        attachments: Attachments::default(),
        draft_id: None,
        version: None,
        list_id: None,
        category: ore_core::Category::Primary,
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
        progress: Progress { cursor: Some(SyncCursor::new(cursor)), reached_end: true, caught_up: true },
        known: known.iter().map(|remote| reference(remote)).collect(),
        ..SyncState::default()
    }
}

fn names(changes: &ChangeSet) -> Vec<&str> {
    changes.upserts.iter().map(|header| header.reference.as_str()).collect()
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
    assert!(first.more());
    assert_eq!(first.cursor, Some(SyncCursor::new("2")));
    assert!(!first.reached_end && first.vanished.is_empty());

    let rest = session.sync(&SyncScope::Account, &read("2", &["m1", "m2"])).unwrap();
    assert_eq!(names(&rest), ["m3"]);
    assert!(!rest.more());
    assert_eq!(rest.cursor, Some(SyncCursor::new("3")));
    assert!(rest.reached_end, "everything there is has been read");

    let nothing = session.sync(&SyncScope::Account, &read("3", &["m1", "m2", "m3"])).unwrap();
    assert!(names(&nothing).is_empty() && !nothing.more());
    assert_eq!(nothing.cursor, None, "the cursor stays where it is");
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
    assert_eq!(changed.upserts[0].flags, Flags::FLAGGED);
    assert_eq!(changed.cursor, Some(SyncCursor::new("4")));

    server.delete(&reference("m2"));
    server.put(header("m4", "Projects", 9));
    let state = read("4", &["m1", "m2", "m3"]);
    let after = session.sync(&SyncScope::Account, &state).unwrap();
    assert_eq!(names(&after), ["m4"]);
    assert_eq!(after.vanished, [reference("m2")]);
    assert_eq!(after.cursor, Some(SyncCursor::new("6")), "past the deletion too");
}

#[test]
fn a_cursor_the_server_never_gave_reads_the_scope_anew() {
    let mut session = server().batches_of(10).session();
    let synced = session.sync(&SyncScope::Account, &read("99", &["m1", "old"])).unwrap();
    assert!(synced.reset);
    assert_eq!(names(&synced), ["m1", "m2", "m3"]);
    assert!(synced.vanished.is_empty(), "the reset forgets what was held");
    assert_eq!(synced.cursor, Some(SyncCursor::new("3")));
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
    assert_eq!(synced.upserts[0].subject, "Another");
    let all = session.sync(&SyncScope::Account, &SyncState::default());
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

#[test]
fn it_lists_files_by_the_mime_tree_and_leaves_what_the_page_shows_of_them_to_the_message_itself() {
    let source = b"Subject: Logo\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=b\r\n\r\n\
        --b\r\nContent-Type: text/html\r\n\r\n<p>Ours: <img src=\"cid:logo\"></p>\r\n\
        --b\r\nContent-Type: image/png; name=logo.png\r\nContent-ID: <logo>\r\n\
        Content-Disposition: attachment\r\n\r\npng\r\n--b--\r\n";
    let listed = listed(source, reference("m1"), Timestamp::UNIX_EPOCH);
    let shown = |inline: bool| ("logo.png".to_owned(), inline);
    let files = |files: &[Attachment]| files.iter().map(|f| (f.name.clone(), f.inline)).collect::<Vec<_>>();
    assert_eq!(files(listed.attachments.listed()), [shown(false)]);

    let read = ParsedMessage::parse(source).content();
    assert_eq!(files(&read.attachments), [shown(true)], "a picture of the page, once it is read");
}

/// The folders a server sending mail lists: [`listing`] and Sent.
fn sending_listing() -> Vec<RemoteMailbox> {
    listing().into_iter().chain([RemoteMailbox::new(name("Sent"), MailboxRole::Sent, "Sent")]).collect()
}

/// A note from the account's owner to Ploy, `blind` copied blind, built to be sent.
pub(crate) fn note(blind: Address) -> Built {
    let message = OutgoingMessage {
        from: Address::new("Me", "me@demo.example"),
        to: vec![Address::new("Ploy", "ploy@example.com")],
        bcc: vec![blind],
        subject: "Lunch".to_owned(),
        text: "Noon at the usual place?".to_owned(),
        ..OutgoingMessage::default()
    };
    let date = Timestamp::from_second(1_796_428_800).unwrap();
    builder::build(&message, Purpose::Transmission, Stamp { date, unique: 1 })
}

fn anan() -> Address {
    Address::new("Anan", "anan@example.org")
}

#[test]
fn a_source_held_back_comes_once_it_is_let_go_and_holds_up_no_other_session() {
    let server = server();
    server.put_whole(header("m4", "INBOX", 9), *b"Hello.");
    let hold = server.hold(reference("m4"));
    let waiting = std::thread::spawn({
        let mut session = server.session();
        move || session.source(&reference("m4"))
    });
    assert_eq!(server.session().source(&reference("m1")).unwrap(), b"");
    drop(hold);
    assert_eq!(waiting.join().unwrap().unwrap(), b"Hello.");

    let _hold = server.hold(reference("m4"));
    let lost = ServerError::Unavailable("No connection.".to_owned());
    let waiting = std::thread::spawn({
        let mut session = server.session();
        move || session.source(&reference("m4"))
    });
    server.fail_with(Some(lost.clone()));
    assert_eq!(waiting.join().unwrap(), Err(lost));
}

/// The one message the server files in `mailbox`, as a sync from the start gives it, and its source.
fn only_in(server: &DemoServer, mailbox: &str) -> (Header, Vec<u8>) {
    let mut session = server.session();
    let synced = session.sync(&SyncScope::Account, &SyncState::default()).unwrap();
    let filed: Vec<&Header> =
        synced.upserts.iter().filter(|header| header.mailboxes.contains(&name(mailbox))).collect();
    let [only] = filed[..] else { panic!("one message in {mailbox}: {filed:#?}") };
    let source = session.source(&only.reference).unwrap();
    (only.clone(), source)
}

#[test]
fn mail_sent_through_it_is_kept_in_sent_bcc_and_all() {
    let server = DemoServer::new(sending_listing());
    let message = note(anan());
    server.transport().send(&message).unwrap();

    let (copy, source) = only_in(&server, "Sent");
    assert_eq!(copy.subject, "Lunch");
    assert_eq!(copy.message_id.as_deref(), Some(message.message_id.as_str()));
    assert_eq!(copy.received, Timestamp::from_second(1_796_428_800).unwrap(), "when it was sent");
    assert_eq!(copy.flags, Flags::SEEN, "read, as the sender wrote it");
    assert_eq!(copy.bcc, vec![Address::new("", "anan@example.org")], "the sender's copy says who had it blind");
    assert!(String::from_utf8_lossy(&source).starts_with("Bcc: anan@example.org\r\n"));
    assert!(server.message(&copy.reference).is_some());
}

#[test]
fn mail_the_account_sends_itself_arrives_in_its_inbox_too() {
    let server = DemoServer::new(sending_listing()).receiving_at("Me@Demo.example");
    server.transport().send(&note(Address::new("Me", "me@demo.example"))).unwrap();

    let (sent, _) = only_in(&server, "Sent");
    let (arrived, source) = only_in(&server, "INBOX");
    assert_ne!(arrived.reference, sent.reference, "two copies");
    assert_eq!((arrived.flags, arrived.message_id.clone()), (Flags::empty(), sent.message_id.clone()));
    assert!(arrived.bcc.is_empty() && !String::from_utf8_lossy(&source).contains("Bcc:"), "as it went");
}

#[test]
fn a_copy_filed_in_sent_is_filed_once_and_not_beside_the_one_it_kept() {
    let server = DemoServer::new(sending_listing());
    let message = note(anan());
    let mut transport = server.transport();
    transport.file_sent(&message, &name("Sent")).unwrap();
    let (copy, source) = only_in(&server, "Sent");
    assert_eq!((copy.flags, copy.message_id.as_deref()), (Flags::SEEN, Some(message.message_id.as_str())));
    assert!(String::from_utf8_lossy(&source).starts_with("Bcc: anan@example.org\r\n"));
    transport.file_sent(&message, &name("Sent")).unwrap();
    only_in(&server, "Sent");

    let sent_here = DemoServer::new(sending_listing());
    let mut transport = sent_here.transport();
    transport.send(&message).unwrap();
    transport.file_sent(&message, &name("Sent")).unwrap();
    only_in(&sent_here, "Sent");

    let refused = transport.file_sent(&message, &name("Sent Items"));
    assert!(matches!(refused, Err(ServerError::Refused(_))), "{refused:?}");
}

#[test]
fn a_server_out_of_reach_or_with_nowhere_to_keep_it_turns_mail_back() {
    let server = DemoServer::new(sending_listing());
    let away = ServerError::Unavailable("The server can’t be reached.".to_owned());
    server.fail_with(Some(away.clone()));
    assert_eq!(server.transport().send(&note(anan())), Err(SendError::TurnedBack(away)));
    assert_eq!(server.calls(), 1, "a try is a call");

    let without_sent = DemoServer::new(listing());
    let refused = ServerError::Refused("The server has no Sent mailbox.".to_owned());
    assert_eq!(without_sent.transport().send(&note(anan())), Err(SendError::TurnedBack(refused)));
    let mut session = without_sent.session();
    assert!(session.sync(&SyncScope::Account, &SyncState::default()).unwrap().upserts.is_empty());
}

/// The upload of the owner's draft "Plans" to Drafts, in place of the copy `replacing` names.
pub(crate) fn draft_save(replacing: Option<&str>) -> DraftSave {
    DraftSave {
        account: AccountId(1),
        message: MessageId(7),
        copy: OutgoingMessage {
            draft: Some(DraftId::new("6f1c2e0a-5d3b-4c1a-9e2f-0a1b2c3d4e5f")),
            from: Address::new("Me", "me@demo.example"),
            to: vec![anan()],
            subject: "Plans".to_owned(),
            text: "Half written.".to_owned(),
            ..OutgoingMessage::default()
        },
        stamp: Stamp { date: Timestamp::from_second(1_796_428_900).unwrap(), unique: 7 },
        mailbox: name("Drafts"),
        flags: Flags::SEEN.union(Flags::DRAFT),
        replacing: replacing.map(reference),
        tries: 1,
    }
}

/// The folders a server keeping drafts lists: [`listing`] and Drafts.
fn drafts_listing() -> Vec<RemoteMailbox> {
    listing().into_iter().chain([RemoteMailbox::new(name("Drafts"), MailboxRole::Drafts, "Drafts")]).collect()
}

/// `save` as the worker uploads it.
fn upload(server: &DemoServer, save: &DraftSave) -> Result<RemoteRef, ServerError> {
    let source = builder::build(&save.copy, Purpose::Draft, save.stamp).bytes;
    server.session().save_draft(save, &source)
}

#[test]
fn a_draft_saved_to_it_is_kept_in_drafts_in_place_of_the_copy_it_replaces() {
    let server = DemoServer::new(drafts_listing());
    let first = draft_save(None);
    let kept = upload(&server, &first).unwrap();
    let (copy, source) = only_in(&server, "Drafts");
    assert_eq!(copy.reference, kept);
    assert_eq!((copy.subject.as_str(), copy.flags), ("Plans", first.flags));
    assert_eq!((copy.draft_id.as_ref(), copy.received), (first.copy.draft.as_ref(), first.stamp.date));
    assert!(String::from_utf8_lossy(&source).contains("Half written."));

    let again = DraftSave { replacing: Some(kept.clone()), ..draft_save(None) };
    let replaced = upload(&server, &again).unwrap();
    assert_ne!(replaced, kept, "a name no message had");
    assert_eq!(only_in(&server, "Drafts").0.reference, replaced);
    let read = read("1", &[kept.as_str()]);
    let synced = server.session().sync(&SyncScope::Account, &read).unwrap();
    assert_eq!(synced.vanished, vec![kept.clone()], "the copy it replaced went");

    let gone_already = DraftSave { replacing: Some(kept), ..draft_save(None) };
    assert!(upload(&server, &gone_already).is_ok(), "one already gone is passed over");
}

#[test]
fn a_draft_with_nowhere_to_go_is_refused() {
    let server = DemoServer::new(listing());
    let refused = ServerError::Refused("The server has no mailbox “Drafts”.".to_owned());
    assert_eq!(upload(&server, &draft_save(None)), Err(refused));
    let mut session = server.session();
    assert!(session.sync(&SyncScope::Account, &SyncState::default()).unwrap().upserts.is_empty());
}
