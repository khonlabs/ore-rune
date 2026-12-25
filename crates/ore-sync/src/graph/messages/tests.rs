use ore_core::{Address, Attachments, DraftId, DraftVersion, Flags, RemoteMailboxId, RemoteRef, Timestamp};
use serde_json::{Value, json};

use super::{Fetched, Message, fetch, header};
use crate::graph::testing::{Failure, Graph, account, at, message};

fn described(json: Value) -> Message {
    serde_json::from_value(json).unwrap()
}

fn full() -> Value {
    json!({
        "id": "m1",
        "parentFolderId": "f-inbox",
        "conversationId": "conv-1",
        "receivedDateTime": "2026-12-07T02:00:00Z",
        "subject": "Lunch\nplans",
        "from": { "emailAddress": { "name": "Ploy", "address": "ploy@example.com" } },
        "toRecipients": [{ "emailAddress": { "name": "me@outlook.com", "address": "me@outlook.com" } }],
        "ccRecipients": null,
        "bccRecipients": [{ "emailAddress": { "address": "anan@example.org" } }],
        "replyTo": [],
        "internetMessageId": "<lunch@example.com>",
        "bodyPreview": "Noon at   the usual place?",
        "hasAttachments": true,
        "isRead": true,
        "isDraft": false,
        "changeKey": "CQAAABYAAAD",
        "flag": { "flagStatus": "Flagged" },
        "singleValueExtendedProperties": [
            { "id": "String 0x1042", "value": "<plans@example.com>" },
            { "id": "String 0x1039", "value": "<root@example.com> <plans@example.com>" },
            { "id": "String {00020386-0000-0000-C000-000000000046} Name X-Ore-Draft-ID", "value": " draft-7 " },
        ],
    })
}

fn inbox() -> RemoteMailboxId {
    RemoteMailboxId::new("f-inbox")
}

#[test]
fn a_message_is_listed_by_what_graph_says_of_it() {
    let header = header(&described(full()), inbox());

    assert_eq!(header.reference, RemoteRef::new("m1"));
    assert_eq!(header.mailboxes, vec![RemoteMailboxId::new("f-inbox")]);
    assert_eq!(header.received, at(1_796_608_800));
    assert_eq!(header.subject, "Lunch plans");
    assert_eq!(header.from, Address::new("Ploy", "ploy@example.com"));
    // A name that is the address over again is no name.
    assert_eq!(header.to, vec![Address::email("me@outlook.com")]);
    assert!(header.cc.is_empty());
    assert_eq!(header.bcc, vec![Address::email("anan@example.org")]);
    assert_eq!(header.preview, "Noon at the usual place?");
    assert_eq!(header.flags, Flags::SEEN.union(Flags::FLAGGED));
    assert_eq!(header.message_id.as_deref(), Some("lunch@example.com"));
    assert_eq!(header.in_reply_to.as_deref(), Some("plans@example.com"));
    assert_eq!(header.references, vec!["root@example.com".to_owned(), "plans@example.com".to_owned()]);
    assert_eq!(header.thread_hint.as_deref(), Some("conv-1"));
    assert_eq!(header.attachments, Attachments::Unlisted { files: true });
    assert_eq!(header.draft_id, Some(DraftId::new("draft-7")));
    assert_eq!(header.version, None, "what mail received says never changes, whatever else does");
}

#[test]
fn what_was_done_with_a_message_last_says_it_was_answered_or_forwarded() {
    let done = |verb: Option<&str>| {
        let kept: Vec<Value> = verb.iter().map(|verb| json!({ "id": "Integer 0x1081", "value": verb })).collect();
        described(json!({ "id": "m1", "singleValueExtendedProperties": kept })).flags()
    };
    assert_eq!([done(Some("102")), done(Some("103"))], [Flags::ANSWERED; 2], "to who wrote it, or to all");
    assert_eq!(done(Some("104")), Flags::FORWARDED);
    assert_eq!([done(Some("0")), done(Some("109")), done(None)], [Flags::empty(); 3]);
}

#[test]
fn a_message_is_as_large_as_graph_says_however_it_writes_the_propertys_tag() {
    let sized = |id: &str, value: &str| {
        let mut message = full();
        message["singleValueExtendedProperties"] = json!([{ "id": id, "value": value }]);
        header(&described(message), inbox()).size
    };
    assert_eq!(sized("Integer 0xe08", "6116"), Some(6116), "as Graph answers it");
    assert_eq!(sized("Integer 0x0E08", "6116"), Some(6116), "as it was asked");
    assert_eq!(sized("Integer 0x0E08", ""), None);
    assert_eq!(sized("String 0x0E08", "6116"), None, "another property");
    assert_eq!(sized("Integer 0x0E07", "6116"), None, "another property");
    assert_eq!(header(&described(full()), inbox()).size, None, "nothing said of it");
}

#[test]
fn a_draft_is_listed_with_its_version() {
    let mut draft = full();
    draft["isDraft"] = true.into();
    let header = header(&described(draft), inbox());
    assert_eq!(header.version, Some(DraftVersion::new("CQAAABYAAAD")));
}

/// Exchange goes on with a draft for a moment, and the files of a large one are added to it one at a time.
#[test]
fn a_draft_changed_once_making_it_was_over_is_revised() {
    let is_revised = |changed: &str, size: &str, is_draft: bool| {
        let message = json!({
            "id": "m1",
            "createdDateTime": "2026-12-07T02:00:00Z",
            "lastModifiedDateTime": changed,
            "isDraft": is_draft,
            "singleValueExtendedProperties": [{ "id": "Integer 0xe08", "value": size }],
        });
        header(&described(message), inbox()).revised
    };
    assert!(!is_revised("2026-12-07T02:00:03Z", "6116", true));
    assert!(is_revised("2026-12-07T02:02:00Z", "6116", true));
    assert!(!is_revised("2026-12-07T02:06:00Z", "20000000", true), "its files took so long");
    assert!(is_revised("2026-12-07T03:00:00Z", "20000000", true));
    assert!(!is_revised("2026-12-08T02:00:00Z", "6116", false), "mail is flagged and filed, never written on");
    assert!(!header(&described(json!({ "id": "m1", "isDraft": true })), inbox()).revised, "nothing said of it");
}

#[test]
fn flags_say_read_flagged_and_draft_and_a_finished_follow_up_is_no_flag() {
    let flags = |json: Value| described(json).flags();

    assert_eq!(flags(json!({ "id": "m" })), Flags::empty());
    assert_eq!(flags(json!({ "id": "m", "isRead": false, "isDraft": true })), Flags::DRAFT);
    assert_eq!(flags(json!({ "id": "m", "flag": { "flagStatus": "complete" } })), Flags::empty());
    assert_eq!(flags(json!({ "id": "m", "flag": { "flagStatus": "notFlagged" }, "isRead": true })), Flags::SEEN);
}

/// Its place in time is the best Graph gives: listed all the same, it can be read.
#[test]
fn a_message_graph_says_little_of_is_listed_as_well_as_can_be() {
    let bare = header(&described(json!({ "id": "m", "receivedDateTime": "2026-12-07T02:00:00Z" })), inbox());
    assert_eq!(bare.attachments, Attachments::Unlisted { files: false });
    assert_eq!((bare.subject.as_str(), bare.message_id, bare.draft_id), ("", None, None));
    assert_eq!((bare.received, bare.mailboxes), (at(1_796_608_800), vec![inbox()]));

    let made = described(json!({ "id": "m", "createdDateTime": "2026-12-07T02:00:00Z" }));
    assert_eq!(header(&made, inbox()).received, at(1_796_608_800), "when it was made, one never received");
    assert_eq!(header(&described(json!({ "id": "m" })), inbox()).received, Timestamp::UNIX_EPOCH);
}

#[test]
fn an_entry_says_of_its_flags_only_what_it_names() {
    let said = |json: Value| {
        let said = described(json).flags_said();
        (said.set, said.clear)
    };
    assert_eq!(said(json!({ "id": "m", "isRead": true })), (Flags::SEEN, Flags::empty()));
    assert_eq!(said(json!({ "id": "m", "isRead": false })), (Flags::empty(), Flags::SEEN));
    let finished = json!({ "id": "m", "flag": { "flagStatus": "complete" } });
    assert_eq!(said(finished), (Flags::empty(), Flags::FLAGGED), "finished, it is flagged no more");
    assert_eq!(said(json!({ "id": "m", "flag": {}, "isDraft": true })), (Flags::empty(), Flags::empty()));
}

/// Outlook sends under a Message-ID of its own now and then.
#[test]
fn a_message_sent_under_another_message_id_says_the_one_it_was_handed_over_with() {
    let mut sent = full();
    sent["singleValueExtendedProperties"] = json!([{
        "id": "String {00020386-0000-0000-c000-000000000046} Name X-Microsoft-Original-Message-ID",
        "value": "<ore-1@outlook.com>"
    }]);
    let header = header(&described(sent), inbox());
    assert_eq!(header.message_ids().collect::<Vec<_>>(), ["lunch@example.com", "ore-1@outlook.com"]);
}

#[test]
fn messages_are_fetched_many_at_a_time_and_those_gone_named() {
    let graph = Graph::new();
    let api = account(&graph).api;
    let kept = graph.put(&message("Ploy <ploy@example.com>", "Lunch", "lunch@example.com"), "f-inbox", at(10));
    let unsaid = graph.put(&message("Ploy <ploy@example.com>", "Broken", "broken@example.com"), "f-inbox", at(20));
    graph.fail(Failure::refusing(500, "ErrorInternalServerError").at(&format!("/me/messages/{unsaid}?")));

    let gone = "gone".to_owned();
    let ids = [kept.clone(), gone.clone(), unsaid.clone()];

    let Fetched { found, missing, unsaid: left } = fetch(&api, &ids).unwrap();

    assert_eq!((found.len(), left), (1, vec![unsaid]));
    assert_eq!(found[0].id, kept);
    assert_eq!(header(&found[0], inbox()).subject, "Lunch");
    assert_eq!(missing, vec![gone]);
}
