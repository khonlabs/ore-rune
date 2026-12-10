use ore_core::{AccountId, Call, Change, DraftSave, Flags, Refile, RemoteMailboxId, RemoteRef, Stamp, Work};
use ore_mime::builder::{self, Purpose};

use crate::Session;
use crate::demo::tests::draft_save;
use crate::imap::testing::gmail::{ALL_MAIL, SPAM, TRASH, in_all_mail, in_spam, in_trash};
use crate::imap::testing::{TestServer, note};

fn mailbox(name: &str) -> RemoteMailboxId {
    RemoteMailboxId::new(name)
}

fn call(work: Work, references: &[RemoteRef]) -> Call {
    Call { account: AccountId(1), work, references: references.to_vec(), tries: 1 }
}

/// Puts the mailboxes `add` names on and takes those `remove` names off.
fn relabel(add: &[&str], remove: &[&str]) -> Work {
    let names = |names: &[&str]| names.iter().map(|name| mailbox(name)).collect();
    let refile = Refile::Labels { add: names(add), remove: names(remove) };
    Work::Change(Change { set: Flags::empty(), clear: Flags::empty(), refile: Some(refile) })
}

/// Gmail with note 1 in the Inbox, labelled Work, and note 2 in Trash.
fn gmail() -> TestServer {
    let server = TestServer::gmail();
    server.add_label("Work");
    server.add_label("Receipts");
    server.deliver_labelled(ALL_MAIL, &note(1), &[], &["\\Inbox", "Work"]);
    server.deliver_labelled(TRASH, &note(2), &[], &["Receipts"]);
    server
}

fn sorted(mut labels: Vec<String>) -> Vec<String> {
    labels.sort();
    labels
}

#[test]
fn flags_are_set_and_cleared_where_the_message_is() {
    let server = gmail();
    let work = Work::Change(Change { set: Flags::SEEN.union(Flags::FLAGGED), clear: Flags::empty(), refile: None });
    let renamed = server.gmail_session().perform(&call(work, &[in_all_mail(1), in_trash(1)])).unwrap();
    assert!(renamed.is_empty());
    assert_eq!(sorted(server.flags(ALL_MAIL, 1)), ["\\Flagged", "\\Seen"]);
    assert_eq!(sorted(server.flags(TRASH, 1)), ["\\Flagged", "\\Seen"]);
}

#[test]
fn archiving_takes_the_inbox_off_and_labelling_puts_labels_on() {
    let server = gmail();
    let mut session = server.gmail_session();
    let renamed = session.perform(&call(relabel(&["Receipts"], &["INBOX", "Work"]), &[in_all_mail(1)])).unwrap();
    assert!(renamed.is_empty(), "a label changed renames nothing");
    assert_eq!(server.labels(ALL_MAIL, 1), ["Receipts"]);
    let stored: Vec<String> =
        server.take_commands().into_iter().filter(|command| command.contains("X-GM-LABELS")).collect();
    assert_eq!(
        stored,
        ["UID STORE 1 +X-GM-LABELS.SILENT (\"Receipts\")", "UID STORE 1 -X-GM-LABELS.SILENT (\\Inbox \"Work\")"]
    );
}

#[test]
fn what_gmail_alone_files_is_left_as_it_is() {
    let server = gmail();
    let work = relabel(&["[Gmail]/Sent Mail", "[Gmail]/Starred"], &["[Gmail]/Drafts", "[Gmail]/All Mail"]);
    server.gmail_session().perform(&call(work, &[in_all_mail(1)])).unwrap();
    assert_eq!(server.labels(ALL_MAIL, 1), ["\\Inbox", "Work"]);
}

#[test]
fn trash_and_spam_are_folders_mail_moves_into_and_is_renamed_there() {
    let server = gmail();
    server.deliver_labelled(ALL_MAIL, &note(3), &[], &["\\Inbox"]);
    let mut session = server.gmail_session();
    let renamed = session.perform(&call(relabel(&["[Gmail]/Trash"], &["INBOX"]), &[in_all_mail(1)])).unwrap();
    assert_eq!(renamed, [(in_all_mail(1), in_trash(2))]);
    assert_eq!((server.uids(ALL_MAIL), server.uids(TRASH)), (vec![2], vec![1, 2]));
    assert_eq!(server.labels(TRASH, 2), ["Work"], "out of the Inbox, its labels kept");

    let renamed = session.perform(&call(relabel(&["[Gmail]/Spam"], &["INBOX"]), &[in_all_mail(2)])).unwrap();
    assert_eq!(renamed, [(in_all_mail(2), in_spam(1))]);
    assert_eq!(server.uids(ALL_MAIL), Vec::<u32>::new());
}

#[test]
fn mail_taken_out_of_trash_comes_back_to_all_mail_under_a_new_name() {
    let server = gmail();
    let mut session = server.gmail_session();
    let renamed = session.perform(&call(relabel(&["INBOX"], &["[Gmail]/Trash"]), &[in_trash(1)])).unwrap();
    assert_eq!(renamed, [(in_trash(1), in_all_mail(2))]);
    assert_eq!(server.uids(TRASH), Vec::<u32>::new());
    assert_eq!(sorted(server.labels(ALL_MAIL, 2)), ["Receipts", "\\Inbox"]);
}

#[test]
fn mail_taken_out_of_spam_into_a_label_alone_leaves_the_inbox_off() {
    let server = gmail();
    server.deliver_labelled(SPAM, &note(3), &[], &[]);
    let mut session = server.gmail_session();
    let renamed = session.perform(&call(relabel(&["Work"], &["[Gmail]/Spam"]), &[in_spam(1)])).unwrap();
    assert_eq!(renamed, [(in_spam(1), in_all_mail(2))]);
    assert_eq!(server.labels(ALL_MAIL, 2), ["Work"]);
}

#[test]
fn mail_moved_from_trash_to_spam_goes_straight_there() {
    let server = gmail();
    let work = relabel(&["[Gmail]/Spam"], &["[Gmail]/Trash"]);
    let renamed = server.gmail_session().perform(&call(work, &[in_trash(1)])).unwrap();
    assert_eq!(renamed, [(in_trash(1), in_spam(1))]);
}

#[test]
fn deleting_for_good_goes_through_trash() {
    let server = gmail();
    server.deliver_labelled(ALL_MAIL, &note(3), &[], &[]);
    let mut session = server.gmail_session();
    let renamed = session.perform(&call(Work::DeleteForever, &[in_all_mail(1), in_trash(1)])).unwrap();
    assert!(renamed.is_empty());
    assert_eq!((server.uids(ALL_MAIL), server.uids(TRASH)), (vec![2], Vec::new()));
}

#[test]
fn messages_named_under_another_folder_or_numbering_are_passed_over() {
    let server = gmail();
    let stale = crate::imap::testing::named(ALL_MAIL, 99, 1);
    let elsewhere = crate::imap::testing::named("Work", 1, 1);
    let renamed = server.gmail_session().perform(&call(Work::DeleteForever, &[stale, elsewhere])).unwrap();
    assert!(renamed.is_empty());
    assert_eq!(server.uids(ALL_MAIL), [1]);
}

/// The draft `save` describes, saved in Gmail's Drafts.
fn upload(session: &mut impl Session, save: &DraftSave) -> RemoteRef {
    let source = builder::build(&save.copy, Purpose::Draft, save.stamp).bytes;
    session.save_draft(save, &source).expect("Gmail keeps it")
}

#[test]
fn a_draft_is_filed_in_drafts_named_in_all_mail_in_place_of_the_copy_it_replaces() {
    let server = gmail();
    let mut session = server.gmail_session();
    let first = DraftSave { mailbox: mailbox("[Gmail]/Drafts"), ..draft_save(None) };
    let kept = upload(&mut session, &first);
    assert_eq!(kept, in_all_mail(2));
    assert_eq!(server.labels(ALL_MAIL, 2), ["\\Draft"]);
    assert_eq!(sorted(server.flags(ALL_MAIL, 2)), ["\\Draft", "\\Seen"]);

    let again = DraftSave { replacing: Some(kept), stamp: Stamp { unique: 8, ..first.stamp }, ..first };
    assert_eq!(upload(&mut session, &again), in_all_mail(3));
    assert_eq!(server.uids(ALL_MAIL), [1, 3], "the copy it replaced is gone");
    assert_eq!(server.uids(TRASH), [1], "for good, not left in Trash");
}
