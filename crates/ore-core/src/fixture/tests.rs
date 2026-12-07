use std::collections::HashMap;

use super::*;
use crate::{Body, MailStore, MessageId, Scope};

#[test]
fn the_demo_store_builds_with_every_seed() {
    let store = build().unwrap();
    assert_eq!(store.accounts().len(), 2);
    assert_eq!(store.messages_in(Scope::AllInboxes).len(), 8);
    assert_eq!(store.unread_count(Scope::AllInboxes), 3);
    assert_eq!(store.messages_in(Scope::Mailbox(WORK_STARRED)).len(), 1);
    assert_eq!(store.messages_in(Scope::Flagged).len(), 2);
    assert!(SEEDS.iter().all(|s| !s.message_id.is_empty() && !s.body.is_empty()));
}

#[test]
fn replies_join_their_conversations() {
    let store = demo();
    let latest = store.messages_in(Scope::Mailbox(WORK_INBOX))[0];
    assert_eq!(store.conversation(latest).len(), 3);
    let draft = store.messages_in(Scope::Mailbox(PERSONAL_DRAFTS))[0];
    assert_eq!(store.conversation(draft).len(), 2);
}

#[test]
fn the_newest_message_is_a_page_showing_a_picture_of_its_own() {
    let mut store = demo();
    let newest = store.messages_in(Scope::AllInboxes)[0];
    let bodies = bodies(&mut store);
    let body = &bodies[&newest];
    assert!(body.html.as_deref().is_some_and(|html| html.contains("cid:reader-states@ore.example")));
    assert_eq!(body.image("reader-states@ore.example").unwrap().mime_type, "image/svg+xml");
    let parts: Vec<_> =
        store.message(newest).unwrap().attachments.listed().iter().map(|a| (a.part.as_str(), a.inline)).collect();
    assert_eq!(parts, [("2", false), ("3", true)], "the file, then the picture the page shows");
}

#[test]
fn the_spam_carries_a_misleading_link_and_a_picture_on_the_web() {
    let mut store = demo();
    let spam = store.messages_in(Scope::Mailbox(WORK_SPAM))[0];
    let html = bodies(&mut store)[&spam].html.clone().unwrap();
    assert!(html.contains(r#"href="https://prize-claims.example/"#) && html.contains(">www.holidays.example</a>"));
    assert!(html.contains(r#"<img src="http://"#));
}

#[test]
fn every_file_comes_with_its_bytes_and_the_spams_is_a_page_dressed_as_a_pdf() {
    let mut store = demo();
    let spam = store.messages_in(Scope::Mailbox(WORK_SPAM))[0];
    let changes = store.take_changes();
    for message in changes.messages() {
        for file in message.files() {
            let data = changes.file(message.id, &file.part).unwrap_or_else(|| panic!("{} has no bytes", file.name));
            assert_eq!(file.size, data.len() as u64, "{}", file.name);
        }
    }
    let claim = &store.message(spam).unwrap().attachments.listed()[0];
    assert_eq!((claim.name.as_str(), claim.mime_type.as_str()), ("claim-formfdp.html", "application/pdf"));
    assert_eq!(claim.sent_as.as_deref(), Some("claim-form[U+202E]fdp.html"));
    assert!(store.message(spam).is_some_and(|m| m.attachments.listed().iter().all(|a| a.part == "2")));
}

/// The bodies the demo passed on, by message.
fn bodies(store: &mut MailStore) -> HashMap<MessageId, Body> {
    store.take_changes().bodies().map(|(id, body)| (id, body.clone())).collect()
}
