use ore_core::{Address, Attachments, DraftId, DraftVersion, Flags, RemoteMailboxId, RemoteRef, ServerError};
use serde_json::{Value, json};

use super::{Message, fetch, header};
use crate::graph::testing::{Graph, account, at, message};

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

#[test]
fn a_message_is_listed_by_what_graph_says_of_it() {
    let header = header(&described(full())).unwrap();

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
        header(&described(message)).unwrap().size
    };
    assert_eq!(sized("Integer 0xe08", "6116"), Some(6116), "as Graph answers it");
    assert_eq!(sized("Integer 0x0E08", "6116"), Some(6116), "as it was asked");
    assert_eq!(sized("Integer 0x0E08", ""), None);
    assert_eq!(sized("String 0x0E08", "6116"), None, "another property");
    assert_eq!(sized("Integer 0x0E07", "6116"), None, "another property");
    assert_eq!(header(&described(full())).unwrap().size, None, "nothing said of it");
}

#[test]
fn a_draft_is_listed_with_its_version() {
    let mut draft = full();
    draft["isDraft"] = true.into();
    let header = header(&described(draft)).unwrap();
    assert_eq!(header.version, Some(DraftVersion::new("CQAAABYAAAD")));
}

#[test]
fn flags_say_read_flagged_and_draft_and_a_finished_follow_up_is_no_flag() {
    let flags = |json: Value| described(json).flags();

    assert_eq!(flags(json!({ "id": "m" })), Flags::empty());
    assert_eq!(flags(json!({ "id": "m", "isRead": false, "isDraft": true })), Flags::DRAFT);
    assert_eq!(flags(json!({ "id": "m", "flag": { "flagStatus": "complete" } })), Flags::empty());
    assert_eq!(flags(json!({ "id": "m", "flag": { "flagStatus": "notFlagged" }, "isRead": true })), Flags::SEEN);
}

#[test]
fn a_message_graph_says_too_little_of_is_garbled() {
    let mut undated = full();
    undated["receivedDateTime"] = Value::Null;
    let mut nowhere = full();
    nowhere.as_object_mut().unwrap().remove("parentFolderId");

    for json in [undated, nowhere] {
        assert!(matches!(header(&described(json)), Err(ServerError::Garbled(_))));
    }
    let bare =
        header(&described(json!({ "id": "m", "parentFolderId": "f", "receivedDateTime": "2026-12-07T02:00:00Z" })));
    let bare = bare.unwrap();
    assert_eq!(bare.attachments, Attachments::Unlisted { files: false });
    assert_eq!((bare.subject.as_str(), bare.message_id, bare.draft_id), ("", None, None));
}

#[test]
fn messages_are_fetched_many_at_a_time_and_those_gone_named() {
    let graph = Graph::new();
    let api = account(&graph).api;
    let kept = graph.put(&message("Ploy <ploy@example.com>", "Lunch", "lunch@example.com"), "f-inbox", at(10));

    let (found, missing) = fetch(&api, &[kept.clone(), "gone".to_owned()]).unwrap();

    assert_eq!(found.len(), 1);
    assert_eq!(found[0].id, kept);
    assert_eq!(header(&found[0]).unwrap().subject, "Lunch");
    assert_eq!(missing, vec!["gone".to_owned()]);
    assert_eq!(graph.asked().len(), 1);
}
