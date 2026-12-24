use std::collections::HashMap;

use ore_core::{ChangeSet, Header, SyncCursor, SyncScope, ThreadSearch};

use super::super::DemoServer;
use super::super::tests::{header, listing, reference};
use crate::Session;
use crate::session;

/// `header`, answering the message known by `original`.
fn answering(mut header: Header, original: &str) -> Header {
    header.in_reply_to = Some(format!("<{original}@example.com>"));
    header.references = vec![format!("<{original}@example.com>")];
    header
}

/// What the server is asked of the conversation that started with `m1`, by a person who holds
/// `known` of the account, read up to `cursor`.
fn asking(known: &[&str], cursor: Option<&str>) -> ThreadSearch {
    ThreadSearch {
        hint: None,
        message_ids: vec!["m1@example.com".to_owned()],
        mailboxes: listing(),
        cursors: cursor
            .map(|cursor| (SyncScope::Account, SyncCursor::new(cursor)))
            .into_iter()
            .collect::<HashMap<_, _>>(),
        known: session::known(known.iter().map(|name| reference(name))),
    }
}

fn names(found: &[ChangeSet]) -> Vec<&str> {
    found.iter().flat_map(|changes| changes.upserts.iter().map(|header| header.reference.as_str())).collect()
}

#[test]
fn the_rest_of_a_conversation_is_what_links_to_its_ids_outside_the_trash_oldest_first() {
    let server = DemoServer::new(listing());
    server.put(header("m1", "INBOX", 1));
    server.put(answering(header("m2", "Archive", 2), "m1"));
    server.put(answering(header("m3", "Projects", 3), "m2"));
    server.put(answering(header("m4", "Trash", 4), "m1"));
    server.put(header("m5", "INBOX", 5));

    let found = server.session().search_thread(&asking(&["m1"], None)).unwrap();

    assert_eq!(names(&found), ["m2", "m3"], "m3 answers m2, which answers m1; m4 is thrown away");
    assert_eq!(found[0].scope, SyncScope::Account);
    assert!(found[0].cursor.is_none() && !found[0].reset, "no read moves on");
}

#[test]
fn mail_sync_is_yet_to_read_is_left_to_it_and_a_place_never_given_finds_nothing() {
    let server = DemoServer::new(listing());
    server.put(header("m1", "INBOX", 1));
    server.put(answering(header("m2", "Archive", 2), "m1"));
    server.put(answering(header("m3", "INBOX", 3), "m1"));

    assert_eq!(names(&server.session().search_thread(&asking(&["m1"], Some("2"))).unwrap()), ["m2"]);
    assert_eq!(server.session().search_thread(&asking(&["m1"], Some("99"))).unwrap(), Vec::new());
}

#[test]
fn a_conversation_wholly_held_finds_nothing() {
    let server = DemoServer::new(listing());
    server.put(header("m1", "INBOX", 1));
    server.put(answering(header("m2", "Archive", 2), "m1"));

    assert_eq!(server.session().search_thread(&asking(&["m1", "m2"], None)).unwrap(), Vec::new());
}
