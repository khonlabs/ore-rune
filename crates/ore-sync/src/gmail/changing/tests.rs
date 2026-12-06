use std::sync::Arc;

use ore_core::{
    AccountId, Address, Change, DraftId, DraftSave, Flags, MessageId, OutgoingMessage, RemoteMailboxId, Stamp,
    Timestamp,
};
use ore_mime::builder::{self, Purpose};
use ore_net::{FetchError, Method};

use super::*;
use crate::demo::tests::note;
use crate::gmail::testing::{self, Gmail, message};
use crate::{Session, Transport};

fn ids(labels: &[&str]) -> Vec<RemoteMailboxId> {
    labels.iter().map(|label| RemoteMailboxId::new(*label)).collect()
}

fn strings(labels: &[&str]) -> Vec<String> {
    labels.iter().map(|label| (*label).to_owned()).collect()
}

fn change(set: Flags, clear: Flags, refile: Option<Refile<RemoteMailboxId>>) -> Work {
    Work::Change(Change { set, clear, refile })
}

fn call(work: Work, references: &[&str]) -> Call {
    Call {
        account: AccountId(1),
        work,
        references: references.iter().map(|id| RemoteRef::new(*id)).collect(),
        tries: 1,
    }
}

/// The labels Gmail lists for an account with the person's label "Travel".
fn listed() -> Vec<Label> {
    let label = |id: &str, kind: &str| Label { id: id.to_owned(), name: id.to_owned(), kind: kind.to_owned() };
    let system = ["INBOX", "IMPORTANT", "SENT", "DRAFT", "SPAM", "TRASH", "UNREAD", "STARRED", "CATEGORY_SOCIAL"];
    system.into_iter().map(|id| label(id, "system")).chain([label("Label_1", "user")]).collect()
}

#[test]
fn a_change_says_its_flags_and_filing_in_labels_ore_may_set() {
    let refile = Refile::Labels { add: ids(&["Label_1", "SENT"]), remove: ids(&["INBOX", "ore:all-mail", "DRAFT"]) };
    let steps = Steps::of(&change(Flags::SEEN, Flags::FLAGGED, Some(refile)), &listed());
    let expected =
        Steps { add: strings(&["Label_1"]), remove: strings(&["UNREAD", "STARRED", "INBOX"]), ..Steps::default() };
    assert_eq!(steps, expected);
    let unread = Steps::of(&change(Flags::FLAGGED, Flags::SEEN, None), &listed());
    assert_eq!(unread, Steps { add: strings(&["UNREAD", "STARRED"]), ..Steps::default() });
    // Answered and draft are no mark Gmail keeps.
    assert_eq!(Steps::of(&change(Flags::ANSWERED, Flags::DRAFT, None), &listed()), Steps::default());
}

#[test]
fn mail_goes_into_trash_and_out_of_it_by_gmails_own_requests() {
    let trashed = Steps::of(
        &change(Flags::empty(), Flags::empty(), Some(Refile::Labels { add: ids(&["TRASH"]), remove: ids(&["INBOX"]) })),
        &listed(),
    );
    assert_eq!(trashed, Steps { remove: strings(&["INBOX"]), trash: true, ..Steps::default() });
    let restored = Steps::of(
        &change(Flags::empty(), Flags::empty(), Some(Refile::Labels { add: ids(&["INBOX"]), remove: ids(&["TRASH"]) })),
        &listed(),
    );
    assert_eq!(restored, Steps { untrash: true, add: strings(&["INBOX"]), ..Steps::default() });
    assert_eq!(Steps::of(&Work::DeleteForever, &listed()), Steps { trash: true, ..Steps::default() });
}

#[test]
fn a_message_moved_to_a_mailbox_leaves_every_other_place_it_can() {
    let moved = Steps::of(&change(Flags::empty(), Flags::empty(), Some(Refile::To(ids(&["Label_1"])))), &listed());
    let expected = Steps {
        untrash: true,
        add: strings(&["Label_1"]),
        // Sent, Drafts and the marks stay as they are.
        remove: strings(&["INBOX", "IMPORTANT", "SPAM"]),
        trash: false,
    };
    assert_eq!(moved, expected);
}

fn put(gmail: &Gmail, n: i64, labels: &[&str]) -> String {
    let source = message("Ploy <ploy@example.com>", &format!("Note {n}"), &format!("note-{n}@example.com"));
    gmail.put(&source, labels, Timestamp::from_second(1_796_600_000 + n).unwrap())
}

#[test]
fn a_call_changes_each_message_in_steps_and_passes_over_those_gone() {
    let gmail = Gmail::new();
    gmail.label("Label_1", "Travel");
    let first = put(&gmail, 1, &["TRASH", "UNREAD"]);
    let second = put(&gmail, 2, &["TRASH"]);
    let mut session = testing::account(&gmail).session();
    let refile = Refile::Labels { add: ids(&["INBOX", "Label_1"]), remove: ids(&["TRASH"]) };
    let asked = call(change(Flags::SEEN, Flags::empty(), Some(refile)), &[&first, &second, "gone"]);
    assert_eq!(session.perform(&asked), Ok(Vec::new()), "Gmail renames nothing");
    for id in [&first, &second] {
        let mut labels = gmail.labels_of(id).unwrap();
        labels.sort();
        assert_eq!(labels, ["INBOX", "Label_1"]);
    }
    let batches: Vec<String> = gmail
        .asked()
        .iter()
        .filter(|request| request.url.ends_with("/batch/gmail/v1"))
        .map(|request| String::from_utf8_lossy(&request.body).into_owned())
        .collect();
    let [untrash, modify] = batches.as_slice() else { panic!("{batches:?}") };
    assert_eq!(untrash.matches("/untrash HTTP/1.1\r\nContent-Length: 0\r\n").count(), 3);
    assert_eq!(modify.matches("/modify HTTP/1.1").count(), 3);
    assert!(modify.contains(r#"{"addLabelIds":["INBOX","Label_1"],"removeLabelIds":["UNREAD"]}"#), "{modify}");
}

#[test]
fn deleting_for_good_puts_mail_in_trash_last() {
    let gmail = Gmail::new();
    let id = put(&gmail, 1, &["INBOX"]);
    let mut session = testing::account(&gmail).session();
    session.perform(&call(Work::DeleteForever, &[&id])).unwrap();
    assert_eq!(gmail.labels_of(&id).unwrap(), ["INBOX", "TRASH"]);
    let refile = Refile::Labels { add: ids(&["TRASH"]), remove: ids(&["INBOX"]) };
    session.perform(&call(change(Flags::empty(), Flags::empty(), Some(refile)), &[&id])).unwrap();
    assert_eq!(gmail.labels_of(&id).unwrap(), ["TRASH"]);
}

#[test]
fn a_call_gmail_refuses_fails_whole() {
    let gmail = Gmail::new();
    let id = put(&gmail, 1, &["INBOX"]);
    let mut session = testing::account(&gmail).session();
    let refile = Refile::Labels { add: ids(&["Label_9"]), remove: vec![] };
    let refused = session.perform(&call(change(Flags::empty(), Flags::empty(), Some(refile)), &[&id]));
    assert_eq!(refused, Err(ServerError::Refused("Invalid label: Label_9".to_owned())));
}

/// The draft "Plans" to Ploy, answering `answering` when it names a message, as a save uploads it.
fn draft(answering: Option<&str>, replacing: Option<&RemoteRef>) -> (DraftSave, Vec<u8>) {
    let copy = OutgoingMessage {
        draft: Some(DraftId::new("6f1c2e0a-5d3b-4c1a-9e2f-0a1b2c3d4e5f")),
        from: Address::new("Me", "me@gmail.com"),
        to: vec![Address::new("Ploy", "ploy@example.com")],
        subject: "Re: Note 1".to_owned(),
        text: "Half written.".to_owned(),
        in_reply_to: answering.map(str::to_owned),
        references: answering.map(str::to_owned).into_iter().collect(),
        ..OutgoingMessage::default()
    };
    let stamp = Stamp { date: Timestamp::from_second(1_796_428_900).unwrap(), unique: 7 };
    let source = builder::build(&copy, Purpose::Draft, stamp).bytes;
    let save = DraftSave {
        account: AccountId(1),
        message: MessageId(7),
        copy,
        stamp,
        mailbox: RemoteMailboxId::new("DRAFT"),
        flags: Flags::SEEN.union(Flags::DRAFT),
        replacing: replacing.cloned(),
        tries: 1,
    };
    (save, source)
}

#[test]
fn a_draft_is_kept_in_gmails_drafts_in_place_of_the_copy_it_replaces() {
    let gmail = Gmail::new();
    let mut session = testing::account(&gmail).session();
    let (first, source) = draft(None, None);
    let kept = session.save_draft(&first, &source).unwrap();
    assert_eq!(gmail.drafts().iter().map(|(_, message)| message.as_str()).collect::<Vec<_>>(), [kept.as_str()]);
    assert_eq!(gmail.labels_of(kept.as_str()).unwrap(), ["DRAFT"]);
    assert_eq!(gmail.source_of(kept.as_str()).unwrap(), source);

    let (again, source) = draft(None, Some(&kept));
    let replaced = session.save_draft(&again, &source).unwrap();
    assert_eq!(gmail.drafts().iter().map(|(_, message)| message.as_str()).collect::<Vec<_>>(), [replaced.as_str()]);
    assert_eq!(gmail.labels_of(kept.as_str()), None, "the copy it replaced is gone");

    let (gone_already, source) = draft(None, Some(&kept));
    let third = session.save_draft(&gone_already, &source).unwrap();
    assert_eq!(gmail.drafts().len(), 2, "one gone already is passed over");
    assert_ne!(third, replaced);
}

#[test]
fn a_reply_drafted_or_sent_joins_the_conversation_it_answers() {
    let gmail = Gmail::new();
    let original = put(&gmail, 1, &["INBOX"]);
    let conversation = gmail.thread_of(&original);
    let account = testing::account(&gmail);

    let (save, source) = draft(Some("note-1@example.com"), None);
    let kept = account.session().save_draft(&save, &source).unwrap();
    assert_eq!(gmail.thread_of(kept.as_str()), conversation);

    let reply = builder::build(&save.copy, Purpose::Transmission, save.stamp);
    account.transport().send(&reply).unwrap();
    let sent = gmail.ids().into_iter().find(|id| gmail.labels_of(id).unwrap() == ["SENT"]).unwrap();
    assert_eq!(gmail.thread_of(&sent), conversation);

    // One answering mail Gmail doesn't have starts a conversation of its own.
    let (stray, source) = draft(Some("elsewhere@example.com"), None);
    let alone = account.session().save_draft(&stray, &source).unwrap();
    assert_ne!(gmail.thread_of(alone.as_str()), conversation);
}

#[test]
fn mail_sent_names_its_bcc_recipients_and_gmail_keeps_it_in_sent() {
    let gmail = Gmail::new();
    let mut transport = testing::account(&gmail).transport();
    let message = note(Address::new("Anan", "anan@example.org"));
    transport.send(&message).unwrap();
    let [sent] = gmail.ids().try_into().unwrap();
    assert_eq!(gmail.labels_of(&sent).unwrap(), ["SENT"]);
    let source = String::from_utf8(gmail.source_of(&sent).unwrap()).unwrap();
    assert!(source.starts_with("Bcc: anan@example.org\r\n"), "{source}");
    assert_eq!(transport.file_sent(&message, &RemoteMailboxId::new("SENT")), Ok(()), "nothing left to file");
    assert_eq!(gmail.ids().len(), 1);
    let upload = gmail.asked().into_iter().find(|request| request.method == Method::Post).unwrap();
    assert!(upload.url.ends_with("/upload/gmail/v1/users/me/messages/send?uploadType=multipart"));
}

#[test]
fn a_message_whose_answer_never_came_may_have_gone() {
    let gmail = Gmail::new();
    let mut transport = testing::account(&gmail).transport();
    let message = note(Address::new("Anan", "anan@example.org"));

    gmail.cut_off(FetchError::Unanswered("connection reset".to_owned()));
    assert!(matches!(transport.send(&message), Err(SendError::Uncertain(_))));
    gmail.cut_off(FetchError::Unreachable("no route to host".to_owned()));
    assert!(matches!(transport.send(&message), Err(SendError::TurnedBack(ServerError::Unavailable(_)))));
    gmail.fail_with(400, r#"{"error":{"code":400,"message":"Invalid To header"}}"#);
    let refused = ServerError::Refused("Invalid To header".to_owned());
    assert_eq!(transport.send(&message), Err(SendError::TurnedBack(refused)));
    gmail.heal();
    transport.send(&message).unwrap();
    assert_eq!(gmail.ids().len(), 1);
}

#[test]
fn a_draft_whose_answer_never_came_is_saved_again_later() {
    let gmail: Arc<Gmail> = Gmail::new();
    let mut session = testing::account(&gmail).session();
    let (save, source) = draft(None, None);
    gmail.cut_off(FetchError::Unanswered("connection reset".to_owned()));
    assert!(matches!(session.save_draft(&save, &source), Err(ServerError::Unavailable(_))));
}
