use std::collections::{HashMap, HashSet};

use ore_core::server_search::SearchArea;
use ore_core::{
    Attachment, Change, Flags, Header, SearchHits, SearchPage, SearchQuery, SearchToken, ServerError, ServerSearch,
    SyncCursor, SyncScope, TimeZone, Timestamp,
};

use super::super::DemoServer;
use super::super::tests::{header, listing, name, reference};
use crate::Session;

/// What a plain message from Ploy says: `says`.
fn saying(says: &str) -> Vec<u8> {
    format!(
        "From: Ploy <ploy@example.com>\r\nTo: Me <me@demo.example>\r\nSubject: Hello\r\n\
         Content-Type: text/plain; charset=utf-8\r\n\r\n{says}\r\n"
    )
    .into_bytes()
}

/// `header` about `subject`.
fn about(mut header: Header, subject: &str) -> Header {
    header.subject = subject.to_owned();
    header
}

/// A first search for `input` in `area`, by a person who holds nothing of the account.
fn asking(input: &str, area: SearchArea) -> ServerSearch {
    ServerSearch {
        query: SearchQuery::parse(input),
        area,
        mailboxes: listing(),
        cursors: HashMap::new(),
        known: HashSet::new(),
        after: None,
        limit: 25,
        now: Timestamp::from_second(1_797_000_000).unwrap(),
        tz: TimeZone::UTC,
    }
}

/// One page of `search`: each part found, and where the page ended.
fn search(server: &DemoServer, search: &ServerSearch) -> (Vec<SearchHits>, SearchPage) {
    let mut parts = Vec::new();
    let page = server.session().search(search, &mut |part| parts.push(part)).expect("the server answers");
    (parts, page)
}

/// The names of every hit, in order.
fn hits(parts: &[SearchHits]) -> Vec<&str> {
    parts.iter().flat_map(|part| part.hits.iter().map(|hit| hit.as_str())).collect()
}

/// The names of the hits listed for Ore to keep.
fn listed(parts: &[SearchHits]) -> Vec<&str> {
    let changes = parts.iter().flat_map(|part| &part.changes);
    changes.flat_map(|changes| changes.upserts.iter().map(|header| header.reference.as_str())).collect()
}

#[test]
fn a_word_is_found_in_what_a_message_says_or_its_headers_newest_first_and_never_in_the_trash() {
    let server = DemoServer::new(listing());
    server.put_whole(header("m1", "INBOX", 1), saying("The quarterly REPORT, at last."));
    server.put(about(header("m2", "Projects", 2), "Report draft"));
    server.put(about(header("m3", "Trash", 3), "Old report"));
    server.put(header("m4", "INBOX", 4));

    let (parts, page) = search(&server, &asking("report", SearchArea::AllMail));
    assert_eq!(hits(&parts), ["m2", "m1"]);
    assert_eq!(listed(&parts), ["m2", "m1"], "Ore holds none of them");
    assert_eq!(parts[0].changes[0].cursor, None, "a search moves no read on");
    assert_eq!(page, SearchPage::default(), "every hit given");

    let anywhere = search(&server, &asking("report", SearchArea::Anywhere)).0;
    assert_eq!(hits(&anywhere), ["m3", "m2", "m1"]);
    let projects = search(&server, &asking("report", SearchArea::Mailboxes(vec![name("Projects")]))).0;
    assert_eq!(hits(&projects), ["m2"]);
    let without = search(&server, &asking("-report", SearchArea::AllMail)).0;
    assert_eq!(hits(&without), ["m4"]);
    let either = search(&server, &asking("quarterly OR draft from:ploy", SearchArea::AllMail)).0;
    assert_eq!(hits(&either), ["m2", "m1"]);
}

#[test]
fn a_page_lists_its_limit_of_new_hits_and_the_next_goes_on_below_them() {
    let server = DemoServer::new(listing());
    for n in 1..=5 {
        server.put(header(&format!("m{n}"), "INBOX", n));
    }
    let mut asked = asking("about", SearchArea::AllMail);
    asked.limit = 2;
    let mut pages = Vec::new();
    loop {
        let (parts, page) = search(&server, &asked);
        let frontier: Vec<String> = page.frontier.iter().map(|hit| hit.as_str().to_owned()).collect();
        pages.push((hits(&parts).join(" "), frontier));
        asked.after = page.next;
        if asked.after.is_none() {
            break;
        }
    }
    let at = |hit: &str| vec![hit.to_owned()];
    assert_eq!(pages, [("m5 m4".to_owned(), at("m4")), ("m3 m2".to_owned(), at("m2")), ("m1".to_owned(), Vec::new())]);
}

#[test]
fn hits_ore_holds_come_free_and_mail_sync_is_yet_to_read_is_left_to_it() {
    let server = DemoServer::new(listing());
    for n in 1..=3 {
        server.put(header(&format!("m{n}"), "INBOX", n));
    }
    let mut asked = asking("about", SearchArea::AllMail);
    asked.cursors.insert(SyncScope::Account, SyncCursor::new("3"));
    asked.known = [reference("m2"), reference("m3")].into();
    asked.limit = 1;
    server.change(&reference("m3"), &Change { set: Flags::FLAGGED, clear: Flags::empty(), refile: None });
    server.put(header("m4", "INBOX", 4));

    let (parts, page) = search(&server, &asked);
    assert_eq!(hits(&parts), ["m3", "m2", "m1"], "m3 changed since, but Ore holds it; m4 is new");
    assert_eq!(listed(&parts), ["m1"], "the limit counts only what Ore lacks");
    assert_eq!(page, SearchPage::default());

    asked.cursors.insert(SyncScope::Account, SyncCursor::new("99"));
    assert_eq!(search(&server, &asked), (Vec::new(), SearchPage::default()), "sync reads it anew first");
}

#[test]
fn flags_files_and_dates_narrow_what_is_found() {
    let server = DemoServer::new(listing());
    let day = 86_400;
    server.put(header("m1", "INBOX", 0));
    let mut read = header("m2", "INBOX", 2 * day);
    read.flags = Flags::SEEN | Flags::FLAGGED;
    server.put(read);
    let mut with_file = header("m3", "INBOX", 4 * day);
    with_file.attachments = vec![Attachment {
        part: "2".to_owned(),
        name: "report.pdf".to_owned(),
        sent_as: None,
        mime_type: "application/pdf".to_owned(),
        size: 1_024,
        content_id: None,
        inline: false,
    }]
    .into();
    server.put(with_file);

    let found = |input: &str| hits(&search(&server, &asking(input, SearchArea::AllMail)).0).join(" ");
    assert_eq!(found("is:unread"), "m3 m1");
    assert_eq!(found("is:flagged"), "m2");
    assert_eq!(found("has:attachment"), "m3");
    assert_eq!(found("filename:report"), "m3");
    assert_eq!(found("report"), "m3", "a word finds what files are called, as Gmail’s does");
    assert_eq!(found("after:2026/12/06 before:2026/12/08"), "m2", "the days the mail came, in the person’s zone");
}

#[test]
fn a_page_from_where_no_search_of_it_stopped_is_garbled_and_a_failing_server_fails_it() {
    let server = DemoServer::new(listing());
    let mut asked = asking("about", SearchArea::AllMail);
    asked.after = Some(SearchToken::new("page 2"));
    let garbled = server.session().search(&asked, &mut |_| {});
    assert!(matches!(garbled, Err(ServerError::Garbled(_))), "{garbled:?}");

    server.fail_with(Some(ServerError::Unavailable("Offline.".to_owned())));
    let failed = server.session().search(&asking("about", SearchArea::AllMail), &mut |_| {});
    assert!(matches!(failed, Err(ServerError::Unavailable(_))), "{failed:?}");
}
