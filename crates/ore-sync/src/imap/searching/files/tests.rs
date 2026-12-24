use ore_core::server_search::SearchArea;
use ore_core::{Reached, SearchHits, Timestamp};

use super::*;
use crate::imap::searching::tests::{asking, listed, mail, search};
use crate::imap::testing::{Held, TestServer, Trouble, mailbox, named, scope};
use crate::session::learn;

/// A message from Ploy about `subject`, saying `says`, with `parts` beside its text.
fn carrying(subject: &str, says: &str, parts: &[&str]) -> String {
    let parts: String = parts.iter().map(|part| format!("--b\r\n{part}\r\n")).collect();
    format!(
        "From: Ploy <ploy@example.com>\r\nTo: Me <me@example.com>\r\nSubject: {subject}\r\n\
         Date: Tue, 1 Jan 2030 09:00:00 +0000\r\nMessage-ID: <{subject}@example.com>\r\nMIME-Version: 1.0\r\n\
         Content-Type: multipart/mixed; boundary=b\r\n\r\n\
         --b\r\nContent-Type: text/plain\r\n\r\n{says}\r\n{parts}--b--\r\n"
    )
}

const PDF: &str =
    "Content-Type: application/pdf; name=\"Report Q3.pdf\"\r\nContent-Disposition: attachment\r\n\r\n%PDF";
/// A spreadsheet called "ใบเสนอราคา.xlsx".
const QUOTATION: &str = "Content-Type: application/octet-stream\r\nContent-Disposition: attachment;\r\n \
     filename*=UTF-8''%E0%B9%83%E0%B8%9A%E0%B9%80%E0%B8%AA%E0%B8%99%E0%B8%AD%E0%B8%A3%E0%B8%B2%E0%B8%84%E0%B8%B2.xlsx\
     \r\n\r\nPK";

/// The hits of a page, by UID.
fn hits(parts: &[SearchHits]) -> Vec<u32> {
    parts
        .iter()
        .flat_map(|part| &part.hits)
        .map(|hit| hit.as_str().rsplit(':').next().unwrap().parse().unwrap())
        .collect()
}

fn archive() -> SearchArea {
    SearchArea::Mailboxes(vec![mailbox("Archive")])
}

#[test]
fn what_is_asked_of_files_is_looked_for_in_what_the_rest_of_a_search_finds() {
    let server = TestServer::new();
    server.deliver("Archive", &carrying("Report", "The invoice.", &[PDF]), &[]);
    server.deliver("Archive", &carrying("Quotation", "Before the invoice.", &[QUOTATION]), &[]);
    server.deliver("Archive", &carrying("Lunch", "Noodles?", &[PDF]), &[]);
    server.deliver("Archive", &mail("Plain", "An invoice."), &[]);
    let mut session = server.session();
    for (input, found) in [
        ("invoice has:attachment", &[2, 1][..]),
        ("invoice -has:attachment", &[4]),
        ("invoice filename:report", &[1]),
        ("invoice filename:ใบเสนอราคา", &[2]),
        ("invoice -filename:report", &[4, 2]),
        ("invoice filename:report OR filename:xlsx", &[2, 1]),
        ("invoice filename:lunch", &[]),
    ] {
        server.take_commands();
        let asked = asking(&mut session, input, archive(), &[], None, 25);
        let (parts, page) = search(&mut session, &asked);
        assert_eq!(hits(&parts), found, "{input:?}");
        assert_eq!(page.next, None, "{input:?}");
        let mut asked = server.take_commands();
        asked.retain(|command| command.starts_with("UID SEARCH"));
        assert_eq!(asked.len(), 1, "{input:?}: {asked:?}");
        assert!(asked[0].starts_with("UID SEARCH OR SUBJECT \"invoice\""), "the rest of {input:?}: {asked:?}");
    }
}

#[test]
fn a_search_for_files_alone_looks_through_every_message_ore_lacks() {
    let server = TestServer::new();
    server.deliver("Archive", &carrying("Old", "One.", &[PDF]), &[]);
    server.deliver("Archive", &mail("Plain", "Two."), &[]);
    server.deliver("Archive", &carrying("Held", "Three.", &[PDF]), &[]);
    let mut session = server.session();
    let mut asked = asking(&mut session, "has:attachment", archive(), &[], None, 25);
    learn(&mut asked.known, [named("Archive", server.validity("Archive"), 3)]);

    let (parts, _) = search(&mut session, &asked);
    assert_eq!(hits(&parts), [1], "the store finds what it holds itself");
    assert_eq!(listed(&parts[0]), ["Old"]);
}

#[test]
fn hits_ore_holds_are_looked_through_too_as_their_words_may_be_the_servers_to_find() {
    let server = TestServer::new();
    server.deliver("INBOX", &carrying("Report", "The invoice.", &[PDF]), &[]);
    server.deliver("INBOX", &mail("Plain", "An invoice."), &[]);
    let mut session = server.session();
    let mut inbox = Held::default();
    inbox.sync_through(&mut session, &scope("INBOX"));

    let asked = asking(&mut session, "invoice filename:report", SearchArea::AllMail, &[("INBOX", &inbox)], None, 25);
    let (parts, _) = search(&mut session, &asked);
    assert_eq!(hits(&parts), [1]);
    assert!(parts[0].changes.is_empty(), "Ore holds it");
}

#[test]
fn a_page_ends_at_its_limit_of_hits_new_to_ore_and_the_next_goes_on_below() {
    let server = TestServer::new();
    for n in 1..=3 {
        server.deliver("Archive", &carrying(&format!("Report {n}"), "The invoice.", &[PDF]), &[]);
        server.deliver("Archive", &mail(&format!("Plain {n}"), "An invoice."), &[]);
    }
    let mut session = server.session();
    let asked = asking(&mut session, "invoice has:attachment", archive(), &[], None, 2);
    let (parts, page) = search(&mut session, &asked);
    assert_eq!(hits(&parts), [5, 3]);
    assert_eq!(page.frontier, came(3), "when the oldest it looked at came");

    let asked = asking(&mut session, "invoice has:attachment", archive(), &[], page.next, 2);
    let (parts, page) = search(&mut session, &asked);
    assert_eq!(hits(&parts), [1]);
    assert_eq!(page.next, None);
}

#[test]
fn a_page_that_looks_far_without_a_hit_says_how_far_and_the_next_goes_on_from_there() {
    let server = TestServer::new();
    server.deliver("Archive", &carrying("Report", "The invoice.", &[PDF]), &[]);
    for n in 0..MOST {
        server.deliver("Archive", &mail(&format!("Plain {n}"), "An invoice."), &[]);
    }
    let mut session = server.session();
    let asked = asking(&mut session, "invoice has:attachment", archive(), &[], None, 25);
    let (parts, page) = search(&mut session, &asked);
    assert_eq!(parts, []);
    assert_eq!(page.frontier, came(2));
    let commands = server.take_commands();
    let asked_of = |command: &&String| command.starts_with("UID FETCH");
    assert_eq!(commands.iter().filter(asked_of).count(), MOST / BATCH, "structures, and no header");

    let asked = asking(&mut session, "invoice has:attachment", archive(), &[], page.next, 25);
    let (parts, page) = search(&mut session, &asked);
    assert_eq!(hits(&parts), [1]);
    assert_eq!(page.next, None);
}

/// A page's frontier where the last message it looked at in its one mailbox is `uid`: the server
/// dates mail by its UID.
fn came(uid: i64) -> Vec<Reached> {
    vec![Reached::Mail(Timestamp::from_second(1_790_000_000 + uid).unwrap())]
}

#[test]
fn a_message_of_a_structure_ore_cant_read_is_judged_by_its_header_and_never_found_by_a_name() {
    let server = TestServer::new();
    let uid = server.deliver("Archive", &carrying("Report", "The invoice.", &[PDF]), &[]);
    server.garble_structure("Archive", uid);
    let mut session = server.session();

    let asked = asking(&mut session, "has:attachment", archive(), &[], None, 25);
    let (parts, _) = search(&mut session, &asked);
    assert_eq!(hits(&parts), [uid]);
    assert!(parts[0].changes[0].upserts[0].attachments.has_files(), "what the store judges it by");
    let asked = asking(&mut session, "filename:report", archive(), &[], None, 25);
    assert_eq!(search(&mut session, &asked).0, []);
}

#[test]
fn a_message_the_server_cant_describe_keeps_no_other_from_being_found() {
    let server = TestServer::new();
    for name in ["One", "Two", "Three"] {
        server.deliver("Archive", &carrying(name, "The invoice.", &[PDF]), &[]);
    }
    server.trouble("Archive", 2, Some(Trouble::Refused));
    let mut session = server.session();

    for query in ["has:attachment", "filename:report"] {
        let asked = asking(&mut session, query, archive(), &[], None, 25);
        assert_eq!(hits(&search(&mut session, &asked).0), [3, 1], "{query}");
    }
}
