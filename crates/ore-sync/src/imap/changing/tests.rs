use jiff::tz::TimeZone;
use ore_core::{
    AccountId, Call, Change, DraftSave, Flags, Refile, RemoteMailboxId, RemoteRef, ServerError, Stamp, Work,
};
use ore_mime::builder::{self, Purpose};

use super::super::testing::{TestServer, mailbox, named, note};
use crate::Session;
use crate::demo::tests::draft_save;

/// A server whose INBOX holds notes 1 to `count`.
fn notes(count: u32) -> TestServer {
    let server = TestServer::new();
    for n in 1..=count {
        server.deliver("INBOX", &note(n), &[]);
    }
    server
}

fn call(work: Work, references: &[RemoteRef], tries: u32) -> Call {
    Call { account: AccountId(1), work, references: references.to_vec(), tries }
}

fn change(set: Flags, clear: Flags, refile: Option<Refile<RemoteMailboxId>>) -> Work {
    Work::Change(Change { set, clear, refile })
}

/// Read, and moved to Archive.
fn read_and_archive() -> Work {
    change(Flags::SEEN, Flags::empty(), Some(Refile::To(vec![mailbox("Archive")])))
}

/// The flags of message `uid` of `mailbox`, in order.
fn flags(server: &TestServer, mailbox: &str, uid: u32) -> Vec<String> {
    let mut flags = server.flags(mailbox, uid);
    flags.sort();
    flags
}

#[test]
fn flags_are_set_and_cleared() {
    let server = TestServer::new();
    server.deliver("INBOX", &note(1), &["\\Seen"]);
    server.deliver("INBOX", &note(2), &[]);
    let work = change(Flags::FLAGGED, Flags::SEEN, None);
    let renamed = server.session().perform(&call(work, &[named("INBOX", 101, 1), named("INBOX", 101, 2)], 1));
    assert_eq!(renamed, Ok(Vec::new()));
    assert_eq!(flags(&server, "INBOX", 1), ["\\Flagged"]);
    assert_eq!(flags(&server, "INBOX", 2), ["\\Flagged"]);
}

#[test]
fn a_move_names_each_message_as_the_server_does_after_it() {
    let server = notes(3);
    let moved = [named("INBOX", 101, 1), named("INBOX", 101, 3)];
    let renamed = server.session().perform(&call(read_and_archive(), &moved, 1)).unwrap();
    let expected = vec![(moved[0].clone(), named("Archive", 104, 1)), (moved[1].clone(), named("Archive", 104, 2))];
    assert_eq!(renamed, expected);
    assert_eq!((server.uids("INBOX"), server.uids("Archive")), (vec![2], vec![1, 2]));
    assert_eq!(flags(&server, "Archive", 1), ["\\Seen"]);
    assert!(server.take_commands().contains(&"UID MOVE 1,3 \"Archive\"".to_owned()));
}

#[test]
fn without_move_a_message_is_copied_then_deleted() {
    let server = notes(3).without("MOVE");
    let renamed = server.session().perform(&call(read_and_archive(), &[named("INBOX", 101, 2)], 1)).unwrap();
    assert_eq!(renamed, vec![(named("INBOX", 101, 2), named("Archive", 104, 1))]);
    assert_eq!((server.uids("INBOX"), server.uids("Archive")), (vec![1, 3], vec![1]));
    let commands = server.take_commands();
    assert!(commands.iter().any(|command| command.starts_with("UID COPY 2 ")), "{commands:?}");
    assert!(commands.contains(&"UID EXPUNGE 2".to_owned()), "{commands:?}");
}

#[test]
fn without_move_a_move_tried_again_doesnt_copy_what_the_try_before_did() {
    let server = notes(3).without("MOVE");
    // The try before copied note 1, and the connection broke before it was deleted. Another
    // message's Message-ID holds note 1's, which a server's search finds as well.
    server.deliver("Archive", &note(1), &["\\Seen"]);
    server.deliver("Archive", &note(1).replace("<note-1@", "<re.note-1@"), &[]);

    let moved = [named("INBOX", 101, 1), named("INBOX", 101, 2)];
    let renamed = server.session().perform(&call(read_and_archive(), &moved, 2)).unwrap();
    let expected = vec![(moved[0].clone(), named("Archive", 104, 1)), (moved[1].clone(), named("Archive", 104, 3))];
    assert_eq!(renamed, expected, "note 1's copy is the one the try before made");
    assert_eq!((server.uids("INBOX"), server.uids("Archive")), (vec![3], vec![1, 2, 3]));
}

#[test]
fn deleting_for_good_takes_only_what_it_names() {
    let server = notes(3);
    // Marked deleted by another device, which leaves it to be expunged.
    server.set_flags("INBOX", 3, &["\\Deleted"]);
    let renamed = server.session().perform(&call(Work::DeleteForever, &[named("INBOX", 101, 1)], 1));
    assert_eq!(renamed, Ok(Vec::new()));
    assert_eq!(server.uids("INBOX"), [2, 3]);
}

#[test]
fn messages_numbered_afresh_or_in_a_mailbox_gone_are_passed_over() {
    let server = notes(2);
    let stale = [named("INBOX", 99, 1), named("Gone", 7, 1), RemoteRef::new("not a name")];
    assert_eq!(server.session().perform(&call(read_and_archive(), &stale, 1)), Ok(Vec::new()));
    assert_eq!(server.session().perform(&call(Work::DeleteForever, &stale, 1)), Ok(Vec::new()));
    assert_eq!((server.uids("INBOX"), server.uids("Archive")), (vec![1, 2], Vec::new()));
}

#[test]
fn a_message_is_filed_in_one_mailbox_at_a_time() {
    let server = notes(1);
    let two = Refile::To(vec![mailbox("Archive"), mailbox("Junk")]);
    let labels = Refile::Labels { add: vec![mailbox("Archive")], remove: Vec::new() };
    for refile in [two, labels] {
        let work = change(Flags::empty(), Flags::empty(), Some(refile));
        let done = server.session().perform(&call(work, &[named("INBOX", 101, 1)], 1));
        assert!(matches!(done, Err(ServerError::Refused(_))), "{done:?}");
    }
    assert_eq!(server.uids("INBOX"), [1]);
}

/// Uploads the draft `save` describes.
fn upload(session: &mut impl Session, save: &DraftSave) -> Result<RemoteRef, ServerError> {
    let source = builder::build(&save.copy, Purpose::Draft, save.stamp).bytes;
    session.save_draft(save, &source)
}

#[test]
fn a_draft_is_filed_in_drafts_in_place_of_the_copy_it_replaces() {
    let server = TestServer::new();
    let mut session = server.session();
    let first = draft_save(None);
    let kept = upload(&mut session, &first).unwrap();
    assert_eq!(kept, named("Drafts", 103, 1));
    assert_eq!(flags(&server, "Drafts", 1), ["\\Draft", "\\Seen"]);
    assert!(server.source("Drafts", 1).unwrap().contains("Half written."));
    let date = first.stamp.date.to_zoned(TimeZone::UTC).strftime("%e-%b-%Y %H:%M:%S +0000").to_string();
    let appended = server.take_commands().into_iter().find(|command| command.starts_with("APPEND"));
    assert!(appended.is_some_and(|command| command.contains(&format!("\"{date}\""))), "dated when it was saved");

    let again = DraftSave { replacing: Some(kept.clone()), stamp: Stamp { unique: 8, ..first.stamp }, ..first.clone() };
    assert_eq!(upload(&mut session, &again), Ok(named("Drafts", 103, 2)));
    assert_eq!(server.uids("Drafts"), [2], "the copy it replaced is gone");

    let gone_already = DraftSave { replacing: Some(kept), stamp: Stamp { unique: 9, ..first.stamp }, ..first };
    assert_eq!(upload(&mut session, &gone_already), Ok(named("Drafts", 103, 3)), "one gone already is passed over");
}

#[test]
fn a_draft_filed_where_the_server_doesnt_say_is_found_by_its_message_id() {
    let server = TestServer::new().without("UIDPLUS");
    server.deliver("Drafts", &note(1), &["\\Draft"]);
    let mut session = server.session();
    let first = draft_save(None);
    let kept = upload(&mut session, &first).unwrap();
    assert_eq!(kept, named("Drafts", 103, 2));

    let again = DraftSave { replacing: Some(kept), stamp: Stamp { unique: 8, ..first.stamp }, ..first };
    assert_eq!(upload(&mut session, &again), Ok(named("Drafts", 103, 3)));
    assert_eq!(server.uids("Drafts"), [1, 3]);
}
