use std::sync::Arc;

use ore_core::{
    AccountId, Address, Change, DraftId, DraftSave, Flags, MessageId, OutgoingMessage, RemoteMailboxId, Stamp,
    Timestamp,
};
use ore_mime::builder::{self, Built, Purpose};
use ore_net::{FetchError, Http, Method, Request};

use super::*;
use crate::gmail::testing::{self, Gmail, message, note};
use crate::{Answered, Fate, Session, Transport};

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
        from: None,
        tries: 1,
    }
}

/// The labels `change` puts on a message, and takes off it, in that account.
fn relabelled(set: Flags, clear: Flags, refile: Option<Refile<RemoteMailboxId>>) -> Relabel {
    Relabel::of(&Change { set, clear, refile }, &listed())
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
    let relabel = relabelled(Flags::SEEN, Flags::FLAGGED, Some(refile));
    let expected = Relabel { add: strings(&["Label_1"]), remove: strings(&["UNREAD", "STARRED", "INBOX"]) };
    assert_eq!(relabel, expected);
    let unread = relabelled(Flags::FLAGGED, Flags::SEEN, None);
    assert_eq!(unread, Relabel { add: strings(&["UNREAD", "STARRED"]), remove: vec![] });
    // Answered and draft are no mark Gmail keeps.
    assert!(relabelled(Flags::ANSWERED, Flags::DRAFT, None).is_empty());
}

#[test]
fn trash_and_spam_are_labels_like_any_other() {
    let labels = |add: &[&str], remove: &[&str]| {
        let refile = Refile::Labels { add: ids(add), remove: ids(remove) };
        relabelled(Flags::empty(), Flags::empty(), Some(refile))
    };
    assert_eq!(labels(&["TRASH"], &["INBOX"]), Relabel { add: strings(&["TRASH"]), remove: strings(&["INBOX"]) });
    assert_eq!(labels(&["INBOX"], &["TRASH"]), Relabel { add: strings(&["INBOX"]), remove: strings(&["TRASH"]) });
}

#[test]
fn a_message_moved_to_a_mailbox_leaves_every_other_place_it_can() {
    let moved = relabelled(Flags::empty(), Flags::empty(), Some(Refile::To(ids(&["Label_1"]))));
    // Sent, Drafts and the marks stay as they are.
    let expected = Relabel { add: strings(&["Label_1"]), remove: strings(&["INBOX", "IMPORTANT", "SPAM", "TRASH"]) };
    assert_eq!(moved, expected);
}

fn put(gmail: &Gmail, n: i64, labels: &[&str]) -> String {
    let source = message("Ploy <ploy@example.com>", &format!("Note {n}"), &format!("note-{n}@example.com"));
    gmail.put(&source, labels, Timestamp::from_second(1_796_600_000 + n).unwrap())
}

/// A conversation in the Inbox: Ploy's note, unread, and two replies to it. Its id, and its
/// messages'.
fn conversation(gmail: &Gmail) -> (String, Vec<String>) {
    let note = put(gmail, 1, &["INBOX", "UNREAD"]);
    let mut messages = vec![note.clone()];
    for n in 2..=3 {
        let reply = format!(
            "From: Ploy <ploy@example.com>\r\nTo: Me <me@gmail.com>\r\nSubject: Re: Note 1\r\n\
             Date: Mon, 7 Dec 2026 10:00:00 +0700\r\nMessage-ID: <reply-{n}@example.com>\r\n\
             In-Reply-To: <note-1@example.com>\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nAgreed.\r\n"
        );
        messages.push(gmail.put(reply.as_bytes(), &["INBOX"], Timestamp::from_second(1_796_600_000 + n).unwrap()));
    }
    let thread = gmail.thread_of(&note).unwrap();
    assert!(messages.iter().all(|message| gmail.thread_of(message).as_ref() == Some(&thread)));
    (thread, messages)
}

fn archive() -> Work {
    change(Flags::empty(), Flags::empty(), Some(Refile::Labels { add: vec![], remove: ids(&["INBOX"]) }))
}

/// Where each change asked of Gmail went, by its path.
fn posted(gmail: &Gmail) -> Vec<String> {
    gmail
        .asked()
        .iter()
        .filter(|request| request.method == Method::Post)
        .map(|request| request.url.trim_start_matches("https://gmail.googleapis.com").to_owned())
        .collect()
}

fn carries(labels: &[String], label: &str) -> bool {
    labels.iter().any(|carried| carried == label)
}

#[test]
fn a_call_changes_every_message_it_names_in_one_request() {
    let gmail = Gmail::new();
    gmail.label("Label_1", "Travel");
    let first = put(&gmail, 1, &["TRASH", "UNREAD"]);
    let second = put(&gmail, 2, &["TRASH"]);
    let mut session = testing::account(&gmail).session();
    let refile = Refile::Labels { add: ids(&["INBOX", "Label_1"]), remove: ids(&["TRASH"]) };
    let asked = call(change(Flags::SEEN, Flags::empty(), Some(refile)), &[&first, &second]);
    assert_eq!(session.perform(&asked).renamed(), Ok(Vec::new()), "Gmail renames nothing");
    for id in [&first, &second] {
        let mut labels = gmail.labels_of(id).unwrap();
        labels.sort();
        assert_eq!(labels, ["INBOX", "Label_1"]);
    }
    assert_eq!(posted(&gmail), ["/gmail/v1/users/me/messages/batchModify"]);
    let request = gmail.asked().into_iter().find(|request| request.method == Method::Post).unwrap();
    let body: serde_json::Value = serde_json::from_slice(&request.body).unwrap();
    let expected =
        json!({ "ids": [first, second], "addLabelIds": ["INBOX", "Label_1"], "removeLabelIds": ["UNREAD", "TRASH"] });
    assert_eq!(body, expected);
}

#[test]
fn one_message_is_changed_by_its_own_request() {
    let gmail = Gmail::new();
    let id = put(&gmail, 1, &["INBOX", "UNREAD"]);
    let mut session = testing::account(&gmail).session();
    let read = || change(Flags::SEEN, Flags::empty(), None);
    session.perform(&call(read(), &[&id])).renamed().unwrap();
    assert_eq!(gmail.labels_of(&id).unwrap(), ["INBOX"]);
    assert_eq!(
        session.perform(&call(read(), &["gone"])).renamed(),
        Ok(Vec::new()),
        "one Gmail no longer has is passed over"
    );
    assert_eq!(
        posted(&gmail),
        [format!("/gmail/v1/users/me/messages/{id}/modify"), "/gmail/v1/users/me/messages/gone/modify".to_owned()]
    );
}

#[test]
fn messages_gmail_no_longer_has_are_passed_over() {
    let gmail = Gmail::new();
    let first = put(&gmail, 1, &["INBOX"]);
    let second = put(&gmail, 2, &["INBOX"]);
    let third = put(&gmail, 3, &["INBOX"]);
    let mut session = testing::account(&gmail).session();
    assert_eq!(session.perform(&call(archive(), &[&first, "gone", &second])).renamed(), Ok(Vec::new()));
    assert!([&first, &second].iter().all(|id| gmail.labels_of(id).unwrap().is_empty()));
    let batch_modify = "/gmail/v1/users/me/messages/batchModify";
    // Turned down, Ore asks which of them Gmail has, and asks again of those.
    assert_eq!(posted(&gmail), [batch_modify, "/batch/gmail/v1", batch_modify]);
    let last = gmail.asked().into_iter().rfind(|request| request.method == Method::Post).unwrap();
    let body: serde_json::Value = serde_json::from_slice(&last.body).unwrap();
    assert_eq!(body["ids"], json!([first, second]));

    assert_eq!(session.perform(&call(archive(), &[&third, "gone"])).renamed(), Ok(Vec::new()));
    assert_eq!(gmail.labels_of(&third).unwrap(), Vec::<String>::new());
    assert_eq!(posted(&gmail).last().unwrap(), &format!("/gmail/v1/users/me/messages/{third}/modify"));
    assert_eq!(session.perform(&call(archive(), &["gone", "lost"])).renamed(), Ok(Vec::new()), "none left to change");
}

#[test]
fn deleting_for_good_puts_mail_in_trash_out_of_spam_and_the_inbox() {
    let gmail = Gmail::new();
    let spam = put(&gmail, 1, &["SPAM"]);
    // Trashed and deleted here before Gmail heard of either.
    let inbox = put(&gmail, 2, &["INBOX"]);
    let mut session = testing::account(&gmail).session();
    session.perform(&call(Work::DeleteForever, &[&spam, &inbox])).renamed().unwrap();
    assert_eq!([&spam, &inbox].map(|id| gmail.labels_of(id).unwrap()), [["TRASH"], ["TRASH"]]);
}

#[test]
fn a_draft_deleted_for_good_is_gone_from_gmail_wherever_it_is() {
    let gmail = Gmail::new();
    let mut session = testing::account(&gmail).session();
    let mut save = || {
        let (save, message) = draft(None);
        session.save_draft(&save, &message).unwrap().reference
    };
    let (sent, thrown_away, kept) = (save(), save(), save());
    gmail.relabel(thrown_away.as_str(), &["TRASH"], &[]);
    let letter = put(&gmail, 1, &["TRASH"]);

    let deleted = [sent.as_str(), "gone", &letter, thrown_away.as_str()];
    assert_eq!(session.perform(&call(Work::DeleteForever, &deleted)).renamed(), Ok(Vec::new()));
    assert_eq!([&sent, &thrown_away].map(|id| gmail.labels_of(id.as_str())), [None, None]);
    assert_eq!(gmail.labels_of(&letter).unwrap(), ["TRASH"], "Gmail empties its Trash of it later");
    assert_eq!(gmail.drafts().iter().map(|(_, id)| id.as_str()).collect::<Vec<_>>(), [kept.as_str()]);
}

#[test]
fn a_call_gmail_refuses_fails_whole() {
    let gmail = Gmail::new();
    let first = put(&gmail, 1, &["INBOX"]);
    let second = put(&gmail, 2, &["INBOX"]);
    let mut session = testing::account(&gmail).session();
    let labelled =
        || change(Flags::empty(), Flags::empty(), Some(Refile::Labels { add: ids(&["Label_9"]), remove: vec![] }));
    let refused = Err(ServerError::Refused("Invalid label: Label_9".to_owned()));
    assert_eq!(session.perform(&call(labelled(), &[&first])).renamed(), refused);
    assert_eq!(
        session.perform(&call(labelled(), &[&first, &second])).renamed(),
        refused,
        "turned down with each message there"
    );
    assert_eq!(gmail.labels_of(&first).unwrap(), ["INBOX"]);
}

#[test]
fn a_label_deleted_since_is_as_good_as_taken_off() {
    let gmail = Gmail::new();
    gmail.label("Label_1", "Travel");
    let first = put(&gmail, 1, &["INBOX", "UNREAD", "Label_1"]);
    let second = put(&gmail, 2, &["INBOX", "UNREAD", "Label_1"]);
    let mut session = testing::account(&gmail).session();
    session.mailboxes().unwrap();
    gmail.remove_label("Label_1");

    // Reading it and taking the label off is one call; that the label is gone doesn't undo the rest.
    let refile = Refile::Labels { add: vec![], remove: ids(&["Label_1"]) };
    let asked = change(Flags::SEEN, Flags::empty(), Some(refile));
    assert_eq!(session.perform(&call(asked.clone(), &[&first])).renamed(), Ok(Vec::new()));
    assert_eq!(session.perform(&call(asked, &[&first, &second])).renamed(), Ok(Vec::new()));
    assert_eq!([&first, &second].map(|id| gmail.labels_of(id).unwrap()), [["INBOX"], ["INBOX"]]);

    // Moving to it can't be done, so nothing is.
    let refile = Refile::Labels { add: ids(&["Label_1"]), remove: ids(&["INBOX"]) };
    let moved = session.perform(&call(change(Flags::empty(), Flags::empty(), Some(refile)), &[&first])).renamed();
    assert_eq!(moved, Err(ServerError::Refused("Invalid label: Label_1".to_owned())));
    assert_eq!(gmail.labels_of(&first).unwrap(), ["INBOX"]);
}

#[test]
fn archiving_a_whole_conversation_takes_it_out_of_gmails_inbox() {
    let gmail = Gmail::new();
    let (thread, messages) = conversation(&gmail);
    let mut session = testing::account(&gmail).session();
    let references: Vec<&str> = messages.iter().map(String::as_str).collect();
    session.perform(&call(archive(), &references)).renamed().unwrap();
    assert!(messages.iter().all(|message| !carries(&gmail.labels_of(message).unwrap(), "INBOX")));
    assert_eq!(gmail.thread_labels(&thread), ["UNREAD"], "the conversation is out of the Inbox too");
}

#[test]
fn changes_run_side_by_side_would_keep_the_conversation_in_gmails_inbox() {
    // Why a call is one request: in a batch, Gmail runs each message's request side by side with
    // the others', each finding the conversation's other messages still in the Inbox.
    let gmail = Gmail::new();
    let (thread, messages) = conversation(&gmail);
    let parts: String = messages
        .iter()
        .enumerate()
        .map(|(n, id)| {
            format!(
                "--B\r\nContent-Type: application/http\r\nContent-ID: <{n}>\r\n\r\n\
                 POST /gmail/v1/users/me/messages/{id}/modify HTTP/1.1\r\nContent-Type: application/json\r\n\r\n\
                 {{\"removeLabelIds\":[\"INBOX\"]}}\r\n"
            )
        })
        .collect();
    let batch = Request::post("https://gmail.googleapis.com/batch/gmail/v1")
        .header("Authorization", "Bearer token-1")
        .body("multipart/mixed; boundary=B", format!("{parts}--B--\r\n"));
    assert_eq!(gmail.send(&batch).unwrap().status, 200);
    assert!(messages.iter().all(|message| !carries(&gmail.labels_of(message).unwrap(), "INBOX")));
    assert!(carries(&gmail.thread_labels(&thread), "INBOX"), "none of its messages is in the Inbox, yet it is");
}

/// The draft "Plans" to Ploy, answering `answering` when it names a message, as a save uploads it.
fn draft(answering: Option<&str>) -> (DraftSave, Built) {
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
    let message = builder::build(&copy, Purpose::Draft, stamp);
    let save = DraftSave {
        account: AccountId(1),
        message: MessageId(7),
        copy,
        stamp,
        mailbox: RemoteMailboxId::new("DRAFT"),
        flags: Flags::SEEN.union(Flags::DRAFT),
        tries: 1,
    };
    (save, message)
}

#[test]
fn a_draft_is_kept_in_gmails_drafts_each_save_as_one_of_its_own() {
    let gmail = Gmail::new();
    let mut session = testing::account(&gmail).session();
    let (save, message) = draft(None);
    let kept = session.save_draft(&save, &message).unwrap().reference;
    let named = |gmail: &Gmail| gmail.drafts().into_iter().map(|(_, message)| message).collect::<Vec<_>>();
    assert_eq!(named(&gmail), [kept.as_str()]);
    assert_eq!(gmail.labels_of(kept.as_str()).unwrap(), ["DRAFT"]);
    assert_eq!(gmail.source_of(kept.as_str()).unwrap(), message.bytes());

    let again = session.save_draft(&save, &message).unwrap().reference;
    assert_eq!(named(&gmail).len(), 2, "the one before goes as a deletion of its own");
    assert_ne!(again, kept);
}

#[test]
fn a_draft_sent_or_discarded_is_deleted_and_leaves_no_copy_in_trash() {
    let gmail = Gmail::new();
    let mut session = testing::account(&gmail).session();
    let (save, message) = draft(None);
    let discarded = session.save_draft(&save, &message).unwrap().reference;
    let kept = session.save_draft(&save, &message).unwrap().reference;
    let mail = put(&gmail, 1, &["INBOX"]);

    session.perform(&call(Work::DeleteForever, &[discarded.as_str(), &mail])).renamed().unwrap();
    assert_eq!(gmail.drafts().iter().map(|(_, message)| message.as_str()).collect::<Vec<_>>(), [kept.as_str()]);
    assert!(gmail.labels_of(discarded.as_str()).is_none(), "gone, not in Trash among what the person threw away");
    assert!(carries(&gmail.labels_of(&mail).unwrap(), "TRASH"), "mail beside it goes to Trash, as ever");

    session.perform(&call(Work::DeleteForever, &[discarded.as_str()])).renamed().unwrap();
    assert_eq!(gmail.drafts().len(), 1, "one gone already is passed over");
}

#[test]
fn a_copy_of_a_draft_let_go_of_is_deleted_while_it_is_a_draft_and_no_longer() {
    let gmail = Gmail::new();
    let mut session = testing::account(&gmail).session();
    let mut save = || {
        let (save, message) = draft(None);
        session.save_draft(&save, &message).unwrap().reference
    };
    let (copy, sent, deleted, unlisted) = (save(), save(), save(), save());
    gmail.relabel(sent.as_str(), &["SENT"], &["DRAFT"]);
    gmail.delete(deleted.as_str());
    gmail.pass_over(unlisted.as_str());

    let of = [&copy, &sent, &deleted, &unlisted].map(|message| message.as_str());
    let Answered { each, rest } = session.perform(&call(Work::LetGo(None), &of));
    assert_eq!((each.len(), rest), (4, None));
    let each: HashMap<RemoteRef, Fate> = each.into_iter().collect();
    assert_eq!([&copy, &sent, &deleted].map(|message| &each[message]), [&Fate::DONE, &Fate::Elsewhere, &Fate::Gone]);
    assert!(matches!(each[&unlisted], Fate::Refused(ServerError::Garbled(_))), "asked again, for Gmail to list it");
    assert_eq!(gmail.labels_of(copy.as_str()), None);
    assert_eq!(gmail.labels_of(sent.as_str()).unwrap(), ["SENT"], "a message sent is no draft's copy to throw away");
}

#[test]
fn a_reply_drafted_or_sent_joins_the_conversation_it_answers() {
    let gmail = Gmail::new();
    let original = put(&gmail, 1, &["INBOX"]);
    let conversation = gmail.thread_of(&original);
    let account = testing::account(&gmail);

    let (save, message) = draft(Some("note-1@example.com"));
    let kept = account.session().save_draft(&save, &message).unwrap().reference;
    assert_eq!(gmail.thread_of(kept.as_str()), conversation);

    let reply = builder::build(&save.copy, Purpose::Transmission, save.stamp);
    account.transport().send(&reply).unwrap();
    let sent = gmail.ids().into_iter().find(|id| gmail.labels_of(id).unwrap() == ["SENT"]).unwrap();
    assert_eq!(gmail.thread_of(&sent), conversation);

    // One answering mail Gmail doesn't have joins the conversation by an earlier message of it.
    let (mut later, _) = draft(Some("elsewhere@example.com"));
    later.copy.references = vec!["note-1@example.com".to_owned(), "elsewhere@example.com".to_owned()];
    let message = builder::build(&later.copy, Purpose::Draft, later.stamp);
    let joined = account.session().save_draft(&later, &message).unwrap().reference;
    assert_eq!(gmail.thread_of(joined.as_str()), conversation);

    // One whose conversation Gmail has nothing of starts one of its own.
    let (stray, message) = draft(Some("elsewhere@example.com"));
    let alone = account.session().save_draft(&stray, &message).unwrap().reference;
    assert_ne!(gmail.thread_of(alone.as_str()), conversation);
}

#[test]
fn a_reply_finds_its_conversation_by_whatever_name_the_message_it_answers_has() {
    let gmail = Gmail::new();
    let account = testing::account(&gmail);
    put(&gmail, 1, &["INBOX"]);
    for name in ["{0F3A-11}@example.com", "a(b)c@example.com", "-x:y|z@example.com"] {
        let source = testing::message("Ploy <ploy@example.com>", "Note 1", name);
        let original = gmail.put(&source, &["INBOX"], Timestamp::from_second(1_796_428_800).unwrap());
        let (save, message) = draft(Some(name));
        let kept = account.session().save_draft(&save, &message).unwrap().reference;
        assert_eq!(gmail.thread_of(kept.as_str()), gmail.thread_of(&original), "{name}");
    }
}

#[test]
fn a_reply_to_a_conversation_deleted_meanwhile_starts_one_of_its_own() {
    let gmail = Gmail::new();
    let account = testing::account(&gmail);
    let (save, message) = draft(Some("note-1@example.com"));

    gmail.delete_before_upload(&put(&gmail, 1, &["INBOX"]));
    let kept = account.session().save_draft(&save, &message).unwrap().reference;
    assert_eq!(gmail.labels_of(kept.as_str()).unwrap(), ["DRAFT"]);

    gmail.delete_before_upload(&put(&gmail, 1, &["INBOX"]));
    let reply = builder::build(&save.copy, Purpose::Transmission, save.stamp);
    let sent = account.transport().send(&reply).unwrap().unwrap();
    assert_eq!(gmail.labels_of(sent.as_str()).unwrap(), ["SENT"]);
    assert_eq!(gmail.ids().len(), 2, "each kept once");
}

#[test]
fn mail_sent_names_its_bcc_recipients_and_gmail_keeps_it_in_sent() {
    let gmail = Gmail::new();
    let mut transport = testing::account(&gmail).transport();
    let message = note("me@gmail.com");
    let kept_as = transport.send(&message).unwrap();
    let [sent] = gmail.ids().try_into().unwrap();
    assert_eq!(kept_as, Some(RemoteRef::new(sent.as_str())), "by the name Gmail calls its copy");
    assert_eq!(gmail.labels_of(&sent).unwrap(), ["SENT"]);
    let source = String::from_utf8(gmail.source_of(&sent).unwrap()).unwrap();
    assert!(source.starts_with("Bcc: Anan <anan@example.org>\r\n"), "{source}");
    assert_eq!(transport.file_sent(&message, &RemoteMailboxId::new("SENT")), Ok(()), "nothing left to file");
    assert_eq!(gmail.ids().len(), 1);
    let upload = gmail.asked().into_iter().find(|request| request.method == Method::Post).unwrap();
    assert!(upload.url.ends_with("/upload/gmail/v1/users/me/messages/send?uploadType=multipart"));
}

#[test]
fn a_message_whose_answer_never_came_may_have_gone() {
    let gmail = Gmail::new();
    let mut transport = testing::account(&gmail).transport();
    let message = note("me@gmail.com");

    gmail.cut_off_uploads(FetchError::Unanswered("connection reset".to_owned()));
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
fn a_message_gmail_failed_on_may_have_gone_but_one_it_was_too_busy_for_didnt() {
    let gmail = Gmail::new();
    let mut transport = testing::account(&gmail).transport();
    for status in [500, 502, 504] {
        gmail.fail_with(status, r#"{"error":{"message":"Internal error encountered."}}"#);
        let sent = transport.send(&note("me@gmail.com"));
        assert!(matches!(sent, Err(SendError::Uncertain(_))), "{status}: {sent:?}");
    }
    gmail.fail_with(503, r#"{"error":{"message":"The service is currently unavailable."}}"#);
    let sent = transport.send(&note("me@gmail.com"));
    assert!(matches!(sent, Err(SendError::TurnedBack(ServerError::Unavailable(_)))), "{sent:?}");
}

#[test]
fn a_draft_gmail_failed_on_is_saved_again_later() {
    let gmail = Gmail::new();
    let mut session = testing::account(&gmail).session();
    let (save, message) = draft(None);
    gmail.fail_with(500, "");
    assert!(matches!(session.save_draft(&save, &message), Err(ServerError::Unavailable(_))));
}

#[test]
fn a_message_gmail_took_went_though_its_answer_cant_be_read() {
    let gmail = Gmail::new();
    let mut transport = testing::account(&gmail).transport();
    gmail.fail_with(200, "<html>");
    assert_eq!(transport.send(&note("me@gmail.com")), Ok(None), "only its copy's name is missing");
}

#[test]
fn a_draft_whose_answer_never_came_is_saved_again_later() {
    let gmail: Arc<Gmail> = Gmail::new();
    let mut session = testing::account(&gmail).session();
    let (save, message) = draft(None);
    gmail.cut_off(FetchError::Unanswered("connection reset".to_owned()));
    assert!(matches!(session.save_draft(&save, &message), Err(ServerError::Unavailable(_))));
}
