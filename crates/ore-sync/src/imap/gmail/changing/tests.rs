use ore_core::{
    AccountId, Call, Change, DraftSave, Flags, Refile, RemoteMailboxId, RemoteRef, ServerError, Stamp, Work,
};
use ore_mime::builder::{self, Purpose};

use crate::Session;
use crate::demo::tests::draft_save;
use crate::imap::testing::gmail::{ALL_MAIL, SPAM, TRASH, in_all_mail, in_spam, in_trash};
use crate::imap::testing::{TestServer, note};

fn mailbox(name: &str) -> RemoteMailboxId {
    RemoteMailboxId::new(name)
}

fn call(work: Work, references: &[RemoteRef]) -> Call {
    Call { account: AccountId(1), work, references: references.to_vec(), from: None, tries: 1 }
}

/// `call`, asked again: what became of the try before isn't known.
fn again(call: &Call) -> Call {
    Call { tries: call.tries + 1, ..call.clone() }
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
    let renamed = server.gmail_session().perform(&call(work, &[in_all_mail(1), in_trash(1)])).renamed().unwrap();
    assert!(renamed.is_empty());
    assert_eq!(sorted(server.flags(ALL_MAIL, 1)), ["\\Flagged", "\\Seen"]);
    assert_eq!(sorted(server.flags(TRASH, 1)), ["\\Flagged", "\\Seen"]);
}

#[test]
fn archiving_takes_the_inbox_off_and_labelling_puts_labels_on() {
    let server = gmail();
    let mut session = server.gmail_session();
    let renamed =
        session.perform(&call(relabel(&["Receipts"], &["INBOX", "Work"]), &[in_all_mail(1)])).renamed().unwrap();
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
    server.gmail_session().perform(&call(work, &[in_all_mail(1)])).renamed().unwrap();
    assert_eq!(server.labels(ALL_MAIL, 1), ["\\Inbox", "Work"]);
}

#[test]
fn trash_and_spam_are_folders_mail_moves_into_and_is_renamed_there() {
    let server = gmail();
    server.deliver_labelled(ALL_MAIL, &note(3), &[], &["\\Inbox"]);
    let mut session = server.gmail_session();
    let renamed = session.perform(&call(relabel(&["[Gmail]/Trash"], &["INBOX"]), &[in_all_mail(1)])).renamed().unwrap();
    assert_eq!(renamed, [(in_all_mail(1), in_trash(2))]);
    assert_eq!((server.uids(ALL_MAIL), server.uids(TRASH)), (vec![2], vec![1, 2]));
    assert_eq!(server.labels(TRASH, 2), ["Work"], "out of the Inbox, its labels kept");

    let renamed = session.perform(&call(relabel(&["[Gmail]/Spam"], &["INBOX"]), &[in_all_mail(2)])).renamed().unwrap();
    assert_eq!(renamed, [(in_all_mail(2), in_spam(1))]);
    assert_eq!(server.uids(ALL_MAIL), Vec::<u32>::new());
}

#[test]
fn mail_taken_out_of_trash_comes_back_to_all_mail_under_a_new_name() {
    let server = gmail();
    let mut session = server.gmail_session();
    let renamed = session.perform(&call(relabel(&["INBOX"], &["[Gmail]/Trash"]), &[in_trash(1)])).renamed().unwrap();
    assert_eq!(renamed, [(in_trash(1), in_all_mail(2))]);
    assert_eq!(server.uids(TRASH), Vec::<u32>::new());
    assert_eq!(sorted(server.labels(ALL_MAIL, 2)), ["Receipts", "\\Inbox"]);
}

#[test]
fn mail_taken_out_of_spam_into_a_label_alone_leaves_the_inbox_off() {
    let server = gmail();
    server.deliver_labelled(SPAM, &note(3), &[], &[]);
    let mut session = server.gmail_session();
    let renamed = session.perform(&call(relabel(&["Work"], &["[Gmail]/Spam"]), &[in_spam(1)])).renamed().unwrap();
    assert_eq!(renamed, [(in_spam(1), in_all_mail(2))]);
    assert_eq!(server.labels(ALL_MAIL, 2), ["Work"]);
}

#[test]
fn mail_moved_from_trash_to_spam_goes_straight_there() {
    let server = gmail();
    let work = relabel(&["[Gmail]/Spam"], &["[Gmail]/Trash"]);
    let renamed = server.gmail_session().perform(&call(work, &[in_trash(1)])).renamed().unwrap();
    assert_eq!(renamed, [(in_trash(1), in_spam(1))]);
}

#[test]
fn deleting_for_good_goes_through_trash() {
    let server = gmail();
    server.deliver_labelled(ALL_MAIL, &note(3), &[], &[]);
    let mut session = server.gmail_session();
    let renamed = session.perform(&call(Work::DeleteForever, &[in_all_mail(1), in_trash(1)])).renamed().unwrap();
    assert!(renamed.is_empty());
    assert_eq!((server.uids(ALL_MAIL), server.uids(TRASH)), (vec![2], Vec::new()));
}

/// Note 2 taken out of Trash into Work alone, on a server that hangs up once it has moved it.
fn restored_as_the_connection_drops() -> (TestServer, Call) {
    let server = gmail();
    server.hang_up_after("UID MOVE");
    (server, call(relabel(&["Work"], &["[Gmail]/Trash"]), &[in_trash(1)]))
}

#[test]
fn mail_moved_out_of_trash_as_the_connection_drops_gets_its_labels_on_the_next() {
    let (server, restore) = restored_as_the_connection_drops();
    let mut session = server.gmail_session();
    // A connection kept from before: the call is made again at once, on a new one.
    session.mailboxes().unwrap();
    assert_eq!(session.perform(&restore).renamed(), Ok(vec![(in_trash(1), in_all_mail(2))]));
    assert_eq!(sorted(server.labels(ALL_MAIL, 2)), ["Receipts", "Work"], "labelled, and out of the Inbox");
    assert_eq!(server.connections(), 2);
}

#[test]
fn mail_moved_out_of_trash_as_the_connection_drops_gets_its_labels_when_asked_again_later() {
    let (server, restore) = restored_as_the_connection_drops();
    let mut session = server.gmail_session();
    let dropped = session.perform(&restore).renamed();
    assert!(matches!(dropped, Err(ServerError::Unavailable(_))), "{dropped:?}");
    assert_eq!(server.uids(TRASH), Vec::<u32>::new(), "it was moved all the same");
    server.deliver_labelled(ALL_MAIL, &note(9), &[], &["\\Inbox"]);
    assert_eq!(session.perform(&again(&restore)).renamed(), Ok(vec![(in_trash(1), in_all_mail(2))]));
    assert_eq!(sorted(server.labels(ALL_MAIL, 2)), ["Receipts", "Work"]);
    assert_eq!(server.labels(ALL_MAIL, 3), ["\\Inbox"], "mail that came meanwhile is left as it is");
}

#[test]
fn mail_moved_out_of_trash_before_ore_restarted_is_refused_not_said_to_be_labelled() {
    let (server, restore) = restored_as_the_connection_drops();
    server.gmail_session().perform(&restore).renamed().unwrap_err();
    let retried = server.gmail_session().perform(&again(&restore)).renamed();
    assert!(matches!(retried, Err(ServerError::Refused(_))), "{retried:?}");
}

#[test]
fn mail_gmail_moved_and_doesnt_show_yet_is_seen_to_once_it_does() {
    let server = gmail();
    let mut session = server.gmail_session();
    let restore = call(relabel(&["Work"], &["[Gmail]/Trash"]), &[in_trash(1)]);
    server.fall_behind(ALL_MAIL);
    let unseen = session.perform(&restore).renamed();
    assert!(matches!(unseen, Err(ServerError::Unavailable(_))), "{unseen:?}");
    assert_eq!(server.uids(TRASH), Vec::<u32>::new(), "it was moved all the same");
    server.catch_up(ALL_MAIL);
    assert_eq!(session.perform(&again(&restore)).renamed(), Ok(vec![(in_trash(1), in_all_mail(2))]));
    assert_eq!(sorted(server.labels(ALL_MAIL, 2)), ["Receipts", "Work"], "labelled, and out of the Inbox");

    let delete = call(Work::DeleteForever, &[in_all_mail(1)]);
    server.fall_behind(TRASH);
    let unseen = session.perform(&delete).renamed();
    assert!(matches!(unseen, Err(ServerError::Unavailable(_))), "{unseen:?}");
    let unseen = session.perform(&again(&delete)).renamed();
    assert!(matches!(unseen, Err(ServerError::Unavailable(_))), "not said to be deleted: {unseen:?}");
    server.catch_up(TRASH);
    assert_eq!(session.perform(&again(&delete)).renamed(), Ok(Vec::new()));
    assert_eq!((server.uids(ALL_MAIL), server.uids(TRASH)), (vec![2], Vec::new()));
}

#[test]
fn mail_gmail_never_shows_where_it_went_is_refused_in_the_end() {
    let server = gmail();
    let mut session = server.gmail_session();
    let restore = call(relabel(&["Work"], &["[Gmail]/Trash"]), &[in_trash(1)]);
    server.fall_behind(ALL_MAIL);
    session.perform(&restore).renamed().unwrap_err();
    let last = session.perform(&Call { tries: super::LOOKS, ..restore }).renamed();
    assert!(matches!(last, Err(ServerError::Refused(_))), "{last:?}");
}

#[test]
fn mail_deleted_in_trash_as_the_connection_drops_is_deleted() {
    let server = gmail();
    server.hang_up_after("UID EXPUNGE");
    let mut session = server.gmail_session();
    let delete = call(Work::DeleteForever, &[in_all_mail(1)]);
    session.perform(&delete).renamed().unwrap_err();
    assert_eq!(session.perform(&again(&delete)).renamed(), Ok(Vec::new()));
    assert_eq!((server.uids(ALL_MAIL), server.uids(TRASH)), (Vec::new(), vec![1]));
}

#[test]
fn a_call_cut_short_in_one_folder_keeps_what_it_did_in_another() {
    let server = gmail();
    server.deliver_labelled(TRASH, &note(3), &[], &[]);
    server.deliver_labelled(SPAM, &note(4), &[], &[]);
    // Spam is seen to whole, and the connection lost once Trash's message has moved.
    server.hang_up_after("UID MOVE 2");
    let restore = call(relabel(&["Work"], &["[Gmail]/Trash", "[Gmail]/Spam"]), &[in_trash(2), in_spam(1)]);
    let mut session = server.gmail_session();
    session.perform(&restore).renamed().unwrap_err();
    let renamed = session.perform(&again(&restore)).renamed().unwrap();
    assert_eq!(renamed, [(in_trash(2), in_all_mail(3)), (in_spam(1), in_all_mail(2))]);
    assert_eq!((server.labels(ALL_MAIL, 2), server.labels(ALL_MAIL, 3)), (vec!["Work".into()], vec!["Work".into()]));
}

#[test]
fn mail_still_in_trash_is_restored_beside_what_a_try_before_lost_sight_of() {
    let server = gmail();
    server.deliver_labelled(TRASH, &note(3), &[], &[]);
    server.expunge(TRASH, 1);
    let restore = call(relabel(&["Work"], &["[Gmail]/Trash"]), &[in_trash(1), in_trash(2)]);
    let retried = server.gmail_session().perform(&again(&restore)).renamed();
    assert!(matches!(retried, Err(ServerError::Refused(_))), "what became of one isn't known: {retried:?}");
    assert_eq!(server.labels(ALL_MAIL, 2), ["Work"], "the other is restored whole");
}

#[test]
fn mail_moved_to_trash_to_be_deleted_as_the_connection_drops_is_deleted_there_on_the_next_try() {
    let server = gmail();
    let delete = call(Work::DeleteForever, &[in_all_mail(1)]);
    server.hang_up_after("UID MOVE");
    let mut session = server.gmail_session();
    session.perform(&delete).renamed().unwrap_err();
    assert_eq!(server.uids(TRASH), [1, 2]);
    assert_eq!(session.perform(&again(&delete)).renamed(), Ok(Vec::new()));
    assert_eq!((server.uids(ALL_MAIL), server.uids(TRASH)), (Vec::new(), vec![1]), "it alone, for good");
}

#[test]
fn mail_moved_to_trash_to_be_deleted_before_ore_restarted_is_refused_not_said_to_be_deleted() {
    let server = gmail();
    let delete = call(Work::DeleteForever, &[in_all_mail(1)]);
    server.hang_up_after("UID MOVE");
    server.gmail_session().perform(&delete).renamed().unwrap_err();
    let retried = server.gmail_session().perform(&again(&delete)).renamed();
    assert!(matches!(retried, Err(ServerError::Refused(_))), "{retried:?}");
}

#[test]
fn a_change_in_a_folder_gmail_wont_open_is_refused_not_taken_as_made() {
    let server = gmail();
    let mut session = server.gmail_session();
    session.mailboxes().unwrap();
    server.break_mailbox(TRASH);
    for work in [relabel(&["Work"], &["[Gmail]/Trash"]), Work::DeleteForever] {
        let done = session.perform(&call(work, &[in_trash(1)])).renamed();
        assert!(matches!(done, Err(ServerError::Refused(_))), "{done:?}");
    }
    server.hide(TRASH);
    let done = session.perform(&call(Work::DeleteForever, &[in_trash(1)])).renamed();
    assert_eq!(done, Ok(Vec::new()), "one Gmail lists no more is passed over");
}

#[test]
fn messages_named_under_another_folder_or_numbering_are_passed_over() {
    let server = gmail();
    let stale = crate::imap::testing::named(ALL_MAIL, 99, 1);
    let elsewhere = crate::imap::testing::named("Work", 1, 1);
    let renamed = server.gmail_session().perform(&call(Work::DeleteForever, &[stale, elsewhere])).renamed().unwrap();
    assert!(renamed.is_empty());
    assert_eq!(server.uids(ALL_MAIL), [1]);
}

/// The draft `save` describes, saved in Gmail's Drafts.
fn upload(session: &mut impl Session, save: &DraftSave) -> RemoteRef {
    session.save_draft(save, &builder::build(&save.copy, Purpose::Draft, save.stamp)).expect("Gmail keeps it").reference
}

#[test]
fn a_draft_is_filed_in_drafts_named_in_all_mail_and_deleted_for_good_once_replaced() {
    let server = gmail();
    let mut session = server.gmail_session();
    let first = DraftSave { mailbox: mailbox("[Gmail]/Drafts"), ..draft_save() };
    let kept = upload(&mut session, &first);
    assert_eq!(kept, in_all_mail(2));
    assert_eq!(server.labels(ALL_MAIL, 2), ["\\Draft"]);
    assert_eq!(sorted(server.flags(ALL_MAIL, 2)), ["\\Draft", "\\Seen"]);

    let again = DraftSave { stamp: Stamp { unique: 8, ..first.stamp }, ..first };
    assert_eq!(upload(&mut session, &again), in_all_mail(3));
    session.perform(&call(Work::DeleteForever, &[kept])).renamed().unwrap();
    assert_eq!(server.uids(ALL_MAIL), [1, 3]);
    assert_eq!(server.uids(TRASH), [1], "for good, not left in Trash");
}

#[test]
fn a_draft_gmail_kept_before_the_connection_dropped_is_kept_once() {
    let server = gmail();
    let mut session = server.gmail_session();
    let first = DraftSave { mailbox: mailbox("[Gmail]/Drafts"), ..draft_save() };
    upload(&mut session, &first);
    let second = DraftSave { stamp: Stamp { unique: 8, ..first.stamp }, ..first };
    server.hang_up_after("APPEND");
    assert_eq!(upload(&mut session, &second), in_all_mail(3));
    assert_eq!(server.uids(ALL_MAIL), [1, 2, 3], "once");

    let later = DraftSave { tries: 2, ..second };
    assert_eq!(upload(&mut server.gmail_session(), &later), in_all_mail(3));
    assert_eq!(server.uids(ALL_MAIL), [1, 2, 3]);
}

#[test]
fn a_draft_gmail_kept_and_doesnt_show_yet_is_found_by_the_next_try() {
    let server = gmail();
    let mut session = server.gmail_session();
    let save = DraftSave { mailbox: mailbox("[Gmail]/Drafts"), ..draft_save() };
    let message = builder::build(&save.copy, Purpose::Draft, save.stamp);
    server.fall_behind(ALL_MAIL);
    for tries in 1..super::LOOKS {
        let unseen = session.save_draft(&DraftSave { tries, ..save.clone() }, &message);
        assert!(matches!(unseen, Err(ServerError::Unavailable(_))), "try {tries}: {unseen:?}");
    }
    assert_eq!(server.uids(ALL_MAIL), [1, 2], "filed once, however often it is looked for");
    server.catch_up(ALL_MAIL);
    let last = DraftSave { tries: super::LOOKS, ..save };
    assert_eq!(session.save_draft(&last, &message), Ok(in_all_mail(2).into()));
    assert_eq!(server.uids(ALL_MAIL), [1, 2]);
}
