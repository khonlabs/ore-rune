use std::collections::HashMap;

use ore_core::server_search::SearchArea;
use ore_core::{
    RemoteMailboxId, RemoteRef, SearchHits, SearchQuery, ServerSearch, SyncScope, ThreadSearch, TimeZone, Timestamp,
};

use crate::Session;
use crate::imap::testing::gmail::{ALL_MAIL, SPAM, TRASH, in_all_mail, in_trash};
use crate::imap::testing::{Held, TestServer};
use crate::session::known;

/// A plain message from Ploy about `subject`, saying `says`.
fn mail(subject: &str, says: &str) -> String {
    format!(
        "From: Ploy <ploy@example.com>\r\nTo: Me <me@example.com>\r\nSubject: {subject}\r\n\
         Date: Tue, 1 Jan 2030 09:00:00 +0000\r\nMessage-ID: <{subject}@example.com>\r\n\
         Content-Type: text/plain; charset=utf-8\r\n\r\n{says}\r\n"
    )
}

/// Gmail with invoices in the Inbox, under Work, in Trash and in Spam, and a note about lunch.
fn gmail() -> TestServer {
    let server = TestServer::gmail();
    server.add_label("Work");
    server.deliver_labelled(ALL_MAIL, &mail("first", "The invoice is attached."), &[], &["\\Inbox"]);
    server.deliver_labelled(ALL_MAIL, &mail("second", "Another invoice."), &[], &["Work"]);
    server.deliver_labelled(ALL_MAIL, &mail("lunch", "Lunch at noon?"), &[], &["\\Inbox"]);
    server.deliver_labelled(TRASH, &mail("binned", "An old invoice."), &[], &[]);
    server.deliver_labelled(SPAM, &mail("junk", "Your invoice prize!"), &[], &[]);
    server
}

fn asking(session: &mut impl Session, input: &str, area: SearchArea, held: Option<&Held>) -> ServerSearch {
    let cursors: HashMap<SyncScope, _> = held
        .and_then(|held| held.state.progress.cursor.clone())
        .map(|cursor| (SyncScope::Account, cursor))
        .into_iter()
        .collect();
    ServerSearch {
        query: SearchQuery::parse(input),
        area,
        mailboxes: session.mailboxes().unwrap(),
        cursors,
        known: held.map(|held| held.state.known.clone()).unwrap_or_default(),
        after: None,
        limit: 25,
        now: Timestamp::from_second(1_900_000_000).unwrap(),
        tz: TimeZone::UTC,
    }
}

/// The subjects of what each part of one page of `search` listed, and the hits it named.
fn found(session: &mut impl Session, search: &ServerSearch) -> (Vec<String>, Vec<RemoteRef>) {
    let mut parts: Vec<SearchHits> = Vec::new();
    session.search(search, &mut |part| parts.push(part)).expect("Gmail answers");
    let mut subjects: Vec<String> = parts
        .iter()
        .flat_map(|part| part.changes.iter().flat_map(|changes| changes.upserts.iter().map(|h| h.subject.clone())))
        .collect();
    subjects.sort();
    let hits = parts.into_iter().flat_map(|part| part.hits).collect();
    (subjects, hits)
}

#[test]
fn a_search_is_gmails_own_in_all_mail() {
    let server = gmail();
    let mut session = server.gmail_session();
    let search = asking(&mut session, "invoice", SearchArea::AllMail, None);
    let (listed, hits) = found(&mut session, &search);
    assert_eq!(listed, ["first", "second"]);
    assert_eq!(hits, [in_all_mail(2), in_all_mail(1)], "newest first");
    let searched = server.take_commands().into_iter().filter(|command| command.contains("X-GM-RAW")).count();
    assert_eq!(searched, 1, "Trash and Spam left out");
    let changes = search_changes(&mut session, &search);
    assert!(changes.iter().all(|scope| *scope == SyncScope::Account));
}

fn search_changes(session: &mut impl Session, search: &ServerSearch) -> Vec<SyncScope> {
    let mut scopes = Vec::new();
    session
        .search(search, &mut |part| scopes.extend(part.changes.into_iter().map(|changes| changes.scope)))
        .expect("Gmail answers");
    scopes
}

#[test]
fn anywhere_looks_in_trash_and_spam_too() {
    let server = gmail();
    let mut session = server.gmail_session();
    let search = asking(&mut session, "invoice", SearchArea::Anywhere, None);
    let (listed, _) = found(&mut session, &search);
    assert_eq!(listed, ["binned", "first", "junk", "second"]);
}

#[test]
fn a_search_of_mailboxes_looks_under_their_labels() {
    let server = gmail();
    let mut session = server.gmail_session();
    let work = SearchArea::Mailboxes(vec![RemoteMailboxId::new("Work"), RemoteMailboxId::new("[Gmail]/Trash")]);
    let search = asking(&mut session, "invoice", work, None);
    let (listed, hits) = found(&mut session, &search);
    assert_eq!(listed, ["binned", "second"]);
    assert_eq!(hits, [in_all_mail(2), in_trash(1)]);
}

#[test]
fn hits_ore_holds_are_named_and_not_listed_again() {
    let server = gmail();
    let mut session = server.gmail_session();
    let mut held = Held::default();
    held.sync_through(&mut session, &SyncScope::Account);
    server.deliver_labelled(ALL_MAIL, &mail("third", "A new invoice."), &[], &["\\Inbox"]);
    let search = asking(&mut session, "invoice", SearchArea::AllMail, Some(&held));
    let (listed, hits) = found(&mut session, &search);
    assert!(listed.is_empty(), "what Ore holds isn't listed, and new mail is sync's to bring");
    assert_eq!(hits, [in_all_mail(2), in_all_mail(1)]);
}

#[test]
fn the_rest_of_a_conversation_is_the_one_gmail_puts_it_in() {
    let server = gmail();
    server.deliver_labelled(ALL_MAIL, &mail("reply", "Thanks for the invoice."), &[], &[]);
    server.join_thread(ALL_MAIL, 4, 1);
    let mut session = server.gmail_session();
    let thread = ThreadSearch {
        hint: Some(format!("{:x}", server.thread(ALL_MAIL, 1))),
        message_ids: vec!["first@example.com".to_owned()],
        mailboxes: session.mailboxes().unwrap(),
        cursors: HashMap::new(),
        known: known([in_all_mail(1)]),
    };
    let sets = session.search_thread(&thread).unwrap();
    let found: Vec<&str> = sets.iter().flat_map(|set| set.upserts.iter().map(|h| h.subject.as_str())).collect();
    assert_eq!(found, ["reply"]);
    assert!(server.take_commands().iter().any(|command| command.contains("X-GM-THRID")));
}
