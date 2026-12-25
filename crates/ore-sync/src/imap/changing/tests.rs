use std::collections::BTreeMap;

use jiff::tz::TimeZone;
use ore_core::{
    AccountId, Call, Change, DraftSave, Flags, Refile, RemoteMailboxId, RemoteRef, ServerError, Stamp, Work,
};
use ore_mime::builder::{self, Purpose};

use super::super::testing::{TestServer, mailbox, named, note};
use crate::demo::tests::draft_save;
use crate::{Answered, Fate, Session};

/// A server whose INBOX holds notes 1 to `count`.
fn notes(count: u32) -> TestServer {
    let server = TestServer::new();
    for n in 1..=count {
        server.deliver("INBOX", &note(n), &[]);
    }
    server
}

fn call(work: Work, references: &[RemoteRef], tries: u32) -> Call {
    Call { account: AccountId(1), work, references: references.to_vec(), from: None, tries }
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
    let renamed = server.session().perform(&call(work, &[named("INBOX", 101, 1), named("INBOX", 101, 2)], 1)).renamed();
    assert_eq!(renamed, Ok(Vec::new()));
    assert_eq!(flags(&server, "INBOX", 1), ["\\Flagged"]);
    assert_eq!(flags(&server, "INBOX", 2), ["\\Flagged"]);
}

#[test]
fn a_move_names_each_message_as_the_server_does_after_it() {
    let server = notes(3);
    let moved = [named("INBOX", 101, 1), named("INBOX", 101, 3)];
    let renamed = server.session().perform(&call(read_and_archive(), &moved, 1)).renamed().unwrap();
    let expected = vec![(moved[0].clone(), named("Archive", 104, 1)), (moved[1].clone(), named("Archive", 104, 2))];
    assert_eq!(renamed, expected);
    assert_eq!((server.uids("INBOX"), server.uids("Archive")), (vec![2], vec![1, 2]));
    assert_eq!(flags(&server, "Archive", 1), ["\\Seen"]);
    assert!(server.take_commands().contains(&"UID MOVE 1,3 \"Archive\"".to_owned()));
}

#[test]
fn without_move_a_message_is_copied_then_deleted() {
    let server = notes(3).without("MOVE");
    let renamed = server.session().perform(&call(read_and_archive(), &[named("INBOX", 101, 2)], 1)).renamed().unwrap();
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
    let renamed = server.session().perform(&call(read_and_archive(), &moved, 2)).renamed().unwrap();
    let expected = vec![(moved[0].clone(), named("Archive", 104, 1)), (moved[1].clone(), named("Archive", 104, 3))];
    assert_eq!(renamed, expected, "note 1's copy is the one the try before made");
    assert_eq!((server.uids("INBOX"), server.uids("Archive")), (vec![3], vec![1, 2, 3]));
}

#[test]
fn without_move_what_the_server_wont_delete_is_left_where_it_was_alone() {
    let archive = || change(Flags::empty(), Flags::empty(), Some(Refile::To(vec![mailbox("Archive")])));
    for without in [&["MOVE"][..], &["MOVE", "UIDPLUS"]] {
        let server = without.iter().fold(notes(2), |server, capability| server.without(capability));
        server.deliver("Archive", &note(3), &[]);
        server.turn_down("UID STORE", &["NO [NOPERM] You may not delete here"]);
        let both = [named("INBOX", 101, 1), named("INBOX", 101, 2)];
        let done = server.session().perform(&call(archive(), &both, 1)).renamed();
        assert!(matches!(done, Err(ServerError::Refused(_))), "{done:?}");
        assert_eq!((server.uids("INBOX"), server.uids("Archive")), (vec![1, 2], vec![1]), "{without:?}");
    }
}

#[test]
fn without_move_what_the_server_has_no_room_for_leaves_no_copy_of_the_rest() {
    let server = notes(2).without("MOVE").taking_at_a_time(1);
    server.turn_down("UID COPY 1 ", &["NO [OVERQUOTA] No room"]);
    let both = [named("INBOX", 101, 1), named("INBOX", 101, 2)];
    let done = server.session().perform(&call(read_and_archive(), &both, 1)).renamed();
    assert!(matches!(done, Err(ServerError::Refused(_))), "{done:?}");
    assert_eq!((server.uids("INBOX"), server.uids("Archive")), (vec![1, 2], vec![]));
}

#[test]
fn without_move_what_is_marked_deleted_and_not_expunged_yet_was_moved() {
    let server = notes(1).without("MOVE");
    server.turn_down("UID EXPUNGE", &["NO [NOPERM] You may not expunge here"]);
    let renamed = server.session().perform(&call(read_and_archive(), &[named("INBOX", 101, 1)], 1)).renamed();
    assert_eq!(renamed, Ok(vec![(named("INBOX", 101, 1), named("Archive", 104, 1))]));
    assert_eq!(flags(&server, "INBOX", 1), ["\\Deleted", "\\Seen"]);
}

/// A move to Trash of message 1 of the Inbox and message 1 of Sent.
fn trash_both() -> (Work, [RemoteRef; 2]) {
    let work = change(Flags::empty(), Flags::empty(), Some(Refile::To(vec![mailbox("Trash")])));
    (work, [named("INBOX", 101, 1), named("Sent", 102, 1)])
}

#[test]
fn without_move_one_copy_stands_for_one_original_alone_whichever_mailbox_they_were_in() {
    let server = TestServer::new().without("MOVE");
    // A note sent to oneself. The try before copied the Inbox's, and broke off before deleting it.
    for held in ["INBOX", "Sent", "Trash"] {
        server.deliver(held, &note(1), &[]);
    }
    let (work, both) = trash_both();
    server.session().perform(&call(work, &both, 2)).renamed().unwrap();
    assert_eq!((server.uids("INBOX"), server.uids("Sent")), (Vec::new(), Vec::new()));
    assert_eq!(server.uids("Trash"), [1, 2], "Sent's is copied before it is deleted");
}

#[test]
fn without_move_another_message_of_the_same_id_isnt_taken_for_a_copy() {
    let server = TestServer::new().without("MOVE");
    let received = format!("Received: from mx.example.com\r\n{}", note(1));
    // The try before moved the Inbox's whole, and broke off before it came to Sent's.
    server.deliver("Trash", &received, &[]);
    server.deliver("Sent", &note(1), &[]);
    let (work, both) = trash_both();
    server.session().perform(&call(work, &both, 2)).renamed().unwrap();
    assert!(server.uids("Sent").is_empty());
    assert_eq!(server.source("Trash", 2), Some(note(1)), "Sent's is copied before it is deleted");
}

#[test]
fn deleting_for_good_takes_only_what_it_names() {
    for server in [notes(3), notes(3).without("UIDPLUS")] {
        // Marked deleted by another device, which leaves it to be expunged.
        server.set_flags("INBOX", 3, &["\\Deleted"]);
        let asked = call(Work::DeleteForever, &[named("INBOX", 101, 1)], 1);
        assert_eq!(server.session().perform(&asked).renamed(), Ok(Vec::new()));
        assert_eq!(server.uids("INBOX"), [2, 3]);
        assert_eq!(flags(&server, "INBOX", 3), ["\\Deleted"]);
    }
}

#[test]
fn messages_numbered_afresh_are_asked_nothing_and_those_in_a_mailbox_gone_are_gone() {
    let server = notes(2);
    let (stale, gone) = (named("INBOX", 99, 1), [named("Gone", 7, 1), RemoteRef::new("not a name")]);
    for (work, of_the_stale) in [(read_and_archive(), Fate::Elsewhere), (Work::DeleteForever, Fate::Gone)] {
        let asked = [&stale, &gone[0], &gone[1]].map(Clone::clone);
        let Answered { each, rest } = server.session().perform(&call(work, &asked, 1));
        let fates: BTreeMap<RemoteRef, Fate> = each.into_iter().collect();
        assert_eq!((&fates[&stale], rest), (&of_the_stale, None));
        assert!(gone.iter().all(|gone| fates[gone] == Fate::Gone));
    }
    assert_eq!((server.uids("INBOX"), server.uids("Archive")), (vec![1, 2], Vec::new()));
}

#[test]
fn a_message_taken_away_meanwhile_costs_the_rest_of_a_change_nothing() {
    for server in [notes(3), notes(3).without("MOVE")] {
        let server = server.refusing_the_gone();
        let mut session = server.session();
        session
            .perform(&call(change(Flags::SEEN, Flags::empty(), None), &[named("INBOX", 101, 3)], 1))
            .renamed()
            .unwrap();
        // Another device deletes one with the mailbox chosen here already.
        server.expunge("INBOX", 1);

        let asked = [named("INBOX", 101, 1), named("INBOX", 101, 2)];
        let renamed = session.perform(&call(read_and_archive(), &asked, 1)).renamed();
        assert_eq!(renamed, Ok(vec![(asked[1].clone(), named("Archive", 104, 1))]));
        assert_eq!((server.uids("INBOX"), server.uids("Archive")), (vec![3], vec![1]));
        let gone = session.perform(&call(read_and_archive(), &asked, 1)).renamed();
        assert_eq!(gone, Ok(Vec::new()), "none of them is there any more");
    }
}

#[test]
fn a_message_deleted_on_a_phone_costs_the_rest_of_a_change_nothing_though_a_search_finds_it_still() {
    let server = TestServer::icloud().refusing_the_gone();
    for n in 1..=2 {
        server.deliver("INBOX", &note(n), &[]);
    }
    let mut session = server.session();
    server.expunge("INBOX", 1);

    let asked = [named("INBOX", 101, 1), named("INBOX", 101, 2)];
    let renamed = session.perform(&call(read_and_archive(), &asked, 1)).renamed();
    assert_eq!(renamed, Ok(vec![(asked[1].clone(), named("Archive", 104, 1))]));
    assert_eq!((server.uids("INBOX").len(), server.uids("Archive")), (0, vec![1]));
    let gone = session.perform(&call(read_and_archive(), &asked, 1)).renamed();
    assert_eq!(gone, Ok(Vec::new()), "none of them is there any more");
}

#[test]
fn a_flag_the_mailbox_doesnt_keep_isnt_asked_of_it() {
    let server = notes(1);
    server.keep_flags("INBOX", &["\\Seen", "\\Answered", "\\Deleted"]);
    let work = change(Flags::SEEN.union(Flags::FORWARDED), Flags::empty(), None);
    let done = server.session().perform(&call(work, &[named("INBOX", 101, 1)], 1)).renamed();
    assert_eq!(done, Ok(Vec::new()));
    assert_eq!(flags(&server, "INBOX", 1), ["\\Seen"]);
}

#[test]
fn a_change_a_mailbox_wont_keep_is_refused_not_taken_as_made() {
    for server in [notes(1), notes(1).without("MOVE")] {
        // Shared with the person to read, as Dovecot says it: whatever else is asked, it answers OK.
        server.keep_flags("INBOX", &["\\Seen"]);
        let mut session = server.session();
        let mut perform = |work: Work| session.perform(&call(work, &[named("INBOX", 101, 1)], 1)).renamed();
        let star = change(Flags::FLAGGED, Flags::empty(), None);
        let trash = change(Flags::empty(), Flags::empty(), Some(Refile::To(vec![mailbox("Trash")])));
        for work in [star, trash, Work::DeleteForever] {
            let done = perform(work.clone());
            assert!(matches!(done, Err(ServerError::Refused(_))), "{work:?}: {done:?}");
        }
        assert_eq!(perform(change(Flags::SEEN, Flags::empty(), None)), Ok(Vec::new()), "what it keeps is done");
        assert_eq!(flags(&server, "INBOX", 1), ["\\Seen"]);
        assert!(server.uids("Trash").is_empty(), "a copy is left nowhere");
    }
}

#[test]
fn a_change_in_a_mailbox_the_server_wont_open_is_refused_not_taken_as_made() {
    let server = notes(1);
    server.break_mailbox("INBOX");
    for work in [read_and_archive(), Work::DeleteForever] {
        let done = server.session().perform(&call(work, &[named("INBOX", 101, 1)], 1)).renamed();
        assert!(matches!(done, Err(ServerError::Refused(_))), "{done:?}");
    }
}

/// `count` messages no two of which are next to one another, so that naming them takes a line as
/// long as it gets.
fn far_apart(count: u32) -> Vec<u32> {
    (0..count).map(|n| 2 * n + 1).collect()
}

#[test]
fn a_change_of_thousands_of_messages_goes_in_commands_a_server_reads() {
    for server in [TestServer::new(), TestServer::new().without("MOVE")] {
        for n in 1..=4_000 {
            server.deliver("INBOX", &note(n), &[]);
        }
        let named_all: Vec<RemoteRef> = far_apart(2_000).into_iter().map(|uid| named("INBOX", 101, uid)).collect();
        let mut session = server.session();
        let renamed = session.perform(&call(read_and_archive(), &named_all, 1)).renamed().unwrap();
        let expected: Vec<(RemoteRef, RemoteRef)> =
            named_all.into_iter().zip((1..).map(|uid| named("Archive", 104, uid))).collect();
        assert!(renamed == expected, "each message named as each command filed it: {}", renamed.len());
        assert_eq!((server.uids("INBOX").len(), server.uids("Archive").len()), (2_000, 2_000));

        let rest: Vec<RemoteRef> = server.uids("INBOX").into_iter().map(|uid| named("INBOX", 101, uid)).collect();
        session.perform(&call(Work::DeleteForever, &rest, 1)).renamed().unwrap();
        assert!(server.uids("INBOX").is_empty());
    }
}

#[test]
fn a_message_is_filed_in_one_mailbox_at_a_time() {
    let server = notes(1);
    let two = Refile::To(vec![mailbox("Archive"), mailbox("Junk")]);
    let labels = Refile::Labels { add: vec![mailbox("Archive")], remove: Vec::new() };
    for refile in [two, labels] {
        let work = change(Flags::empty(), Flags::empty(), Some(refile));
        let done = server.session().perform(&call(work, &[named("INBOX", 101, 1)], 1)).renamed();
        assert!(matches!(done, Err(ServerError::Refused(_))), "{done:?}");
    }
    assert_eq!(server.uids("INBOX"), [1]);
}

/// Uploads the draft `save` describes.
fn upload(session: &mut impl Session, save: &DraftSave) -> Result<RemoteRef, ServerError> {
    session.save_draft(save, &builder::build(&save.copy, Purpose::Draft, save.stamp)).map(|copy| copy.reference)
}

#[test]
fn a_draft_is_filed_in_drafts_flagged_as_one_and_dated_when_it_was_saved() {
    let server = TestServer::new();
    let mut session = server.session();
    let first = draft_save();
    let kept = upload(&mut session, &first).unwrap();
    assert_eq!(kept, named("Drafts", 103, 1));
    assert_eq!(flags(&server, "Drafts", 1), ["\\Draft", "\\Seen"]);
    assert!(server.source("Drafts", 1).unwrap().contains("Half written."));
    let date = first.stamp.date.to_zoned(TimeZone::UTC).strftime("%e-%b-%Y %H:%M:%S +0000").to_string();
    let appended = server.take_commands().into_iter().find(|command| command.starts_with("APPEND"));
    assert!(appended.is_some_and(|command| command.contains(&format!("\"{date}\""))), "dated when it was saved");

    let again = DraftSave { stamp: Stamp { unique: 8, ..first.stamp }, ..first };
    assert_eq!(upload(&mut session, &again), Ok(named("Drafts", 103, 2)), "each save is a message of its own");
}

#[test]
fn a_draft_filed_where_the_server_doesnt_say_is_found_by_its_message_id() {
    let server = TestServer::new().without("UIDPLUS");
    server.deliver("Drafts", &note(1), &["\\Draft"]);
    let mut session = server.session();
    let first = draft_save();
    let kept = upload(&mut session, &first).unwrap();
    assert_eq!(kept, named("Drafts", 103, 2));

    let again = DraftSave { stamp: Stamp { unique: 8, ..first.stamp }, ..first };
    assert_eq!(upload(&mut session, &again), Ok(named("Drafts", 103, 3)));
}

#[test]
fn a_draft_kept_before_the_connection_dropped_is_kept_once() {
    let (server, silent) = (TestServer::new(), TestServer::new().without("UIDPLUS"));
    for server in [server, silent] {
        let mut session = server.session();
        let first = draft_save();
        upload(&mut session, &first).unwrap();

        // The server took it, and its answer never came: asked again at once, on a new connection.
        let second = DraftSave { stamp: Stamp { unique: 8, ..first.stamp }, ..first };
        server.hang_up_after("APPEND");
        assert_eq!(upload(&mut session, &second), Ok(named("Drafts", 103, 2)));
        assert_eq!(server.uids("Drafts"), [1, 2], "once");

        // Or by a later try.
        let later = DraftSave { tries: 2, ..second };
        assert_eq!(upload(&mut server.session(), &later), Ok(named("Drafts", 103, 2)));
        assert_eq!(server.uids("Drafts"), [1, 2]);
    }
}
