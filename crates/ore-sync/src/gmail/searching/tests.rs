use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use ore_core::{RemoteMailboxId, SearchQuery, SyncCursor, SyncState, TimeZone, Timestamp};

use super::*;
use crate::Session;
use crate::gmail::GmailSession;
use crate::gmail::testing::{self, Gmail, message};

fn at(second: i64) -> Timestamp {
    Timestamp::from_second(1_796_600_000 + second).unwrap()
}

/// Gmail with `count` invoices from Ploy in the Inbox, a minute apart, the newest last, and a
/// note about lunch: the invoices' ids.
fn invoices(count: i64) -> (Arc<Gmail>, Vec<String>) {
    let gmail = Gmail::new();
    let ids = (0..count)
        .map(|n| {
            let source =
                message("Ploy <ploy@example.com>", &format!("Invoice {n}"), &format!("invoice-{n}@example.com"));
            gmail.put(&source, &["INBOX"], at(60 * n))
        })
        .collect();
    gmail.put(&message("Mika <mika@example.com>", "Lunch", "lunch@example.com"), &["INBOX"], at(30));
    (gmail, ids)
}

/// What Ore holds of the account once synced to the present, and how far it read.
fn synced(session: &mut GmailSession) -> (HashSet<RemoteRef>, SyncCursor) {
    let mut state = SyncState::default();
    loop {
        let changes = session.sync(&SyncScope::Account, &state).unwrap();
        state.known.extend(changes.upserts.iter().map(|header| header.reference.clone()));
        state.progress.cursor = changes.cursor.clone();
        if !changes.more() {
            return (state.known, state.progress.cursor.unwrap());
        }
    }
}

fn asking(input: &str, area: SearchArea, held: Option<(&HashSet<RemoteRef>, &SyncCursor)>) -> ServerSearch {
    ServerSearch {
        query: SearchQuery::parse(input),
        area,
        mailboxes: Vec::new(),
        cursors: held.map(|(_, cursor)| (SyncScope::Account, cursor.clone())).into_iter().collect::<HashMap<_, _>>(),
        known: held.map(|(known, _)| known.clone()).unwrap_or_default(),
        after: None,
        limit: 25,
        now: at(100_000),
        tz: TimeZone::UTC,
    }
}

/// One page of `search`: each part found, and where the page ended.
fn search(session: &mut GmailSession, search: &ServerSearch) -> (Vec<SearchHits>, SearchPage) {
    let mut parts = Vec::new();
    let page = session.search(search, &mut |part| parts.push(part)).expect("Gmail answers");
    (parts, page)
}

fn references(ids: &[&String]) -> Vec<RemoteRef> {
    ids.iter().map(|id| RemoteRef::new(id.as_str())).collect()
}

fn reached(hit: &str) -> Vec<Reached> {
    vec![Reached::Hit(RemoteRef::new(hit))]
}

fn listed(part: &SearchHits) -> Vec<String> {
    part.changes.iter().flat_map(|changes| changes.upserts.iter().map(|header| header.subject.clone())).collect()
}

#[test]
fn where_a_search_stopped_is_read_back_as_written() {
    let places = vec![
        Place { label: None, page: None, covered: 0 },
        Place { label: Some("Label_1".to_owned()), page: Some("1844".to_owned()), covered: 12 },
    ];
    assert_eq!(read_token(&write_token(&places)), Ok(places));
    for garbled in ["imap-search1\n1 2 INBOX", "gmail-search1\nx - -", "gmail-search1\n1 -"] {
        assert!(matches!(read_token(&SearchToken::new(garbled)), Err(ServerError::Garbled(_))), "{garbled}");
    }
}

#[test]
fn a_search_finds_mail_newest_first_listing_only_what_ore_lacks() {
    let (gmail, ids) = invoices(3);
    gmail.relabel(&ids[0], &["TRASH"], &["INBOX"]);
    let mut session = testing::account(&gmail).session();
    let (mut known, cursor) = synced(&mut session);
    known.remove(&RemoteRef::new(ids[1].as_str()));

    let (parts, page) = search(&mut session, &asking("invoice", SearchArea::AllMail, Some((&known, &cursor))));
    let [part] = parts.as_slice() else { panic!("{parts:?}") };
    assert_eq!(part.hits, references(&[&ids[2], &ids[1]]), "newest first, Trash left out");
    assert_eq!(listed(part), ["Invoice 1"], "only what Ore lacks");
    assert_eq!(part.changes[0].cursor, None);
    assert_eq!(page, SearchPage::default(), "every hit given");

    let (parts, _) = search(&mut session, &asking("invoice", SearchArea::Anywhere, Some((&known, &cursor))));
    assert_eq!(parts[0].hits, references(&[&ids[2], &ids[1], &ids[0]]), "Trash too");
    let (parts, _) = search(&mut session, &asking("from:mika", SearchArea::AllMail, Some((&known, &cursor))));
    assert_eq!(parts[0].hits.len(), 1);
    let (parts, page) = search(&mut session, &asking("nothing-like-it", SearchArea::AllMail, Some((&known, &cursor))));
    assert!(parts.is_empty() && page == SearchPage::default());
}

#[test]
fn a_page_lists_its_limit_of_hits_ore_lacks_and_goes_on_from_there() {
    let (gmail, ids) = invoices(5);
    let mut session = testing::account(&gmail).session();
    let mut asked = asking("invoice", SearchArea::AllMail, None);
    asked.limit = 2;

    let (parts, page) = search(&mut session, &asked);
    assert_eq!(parts[0].hits, references(&[&ids[4], &ids[3]]));
    assert_eq!(page.frontier, reached(&ids[3]));
    asked.after = page.next;
    let (parts, page) = search(&mut session, &asked);
    assert_eq!(parts[0].hits, references(&[&ids[2], &ids[1]]));
    asked.after = page.next;
    let (parts, page) = search(&mut session, &asked);
    assert_eq!(parts[0].hits, references(&[&ids[0]]));
    assert_eq!(page, SearchPage::default());
}

#[test]
fn hits_ore_holds_cost_nothing_however_many_pages_of_gmails_they_take() {
    let (gmail, ids) = invoices(105);
    let mut session = testing::account(&gmail).session();
    let known: HashSet<RemoteRef> = ids[3..].iter().map(|id| RemoteRef::new(id.as_str())).collect();
    let mut asked = asking("invoice", SearchArea::AllMail, None);
    asked.known = known;
    asked.limit = 2;

    let (parts, page) = search(&mut session, &asked);
    assert_eq!(parts[0].hits.len(), 104);
    assert_eq!(listed(&parts[0]), ["Invoice 2", "Invoice 1"]);
    assert_eq!(page.frontier, reached(&ids[1]));
    asked.after = page.next;
    let (parts, page) = search(&mut session, &asked);
    assert_eq!(parts[0].hits, references(&[&ids[0]]));
    assert_eq!(page.next, None);
}

#[test]
fn a_search_in_mailboxes_looks_under_each_label_apart() {
    let (gmail, ids) = invoices(3);
    gmail.label("Label_1", "Paid");
    gmail.relabel(&ids[0], &["Label_1"], &["INBOX"]);
    gmail.relabel(&ids[1], &["SPAM"], &["INBOX"]);
    let mut session = testing::account(&gmail).session();
    let mailboxes = SearchArea::Mailboxes(vec![RemoteMailboxId::new("INBOX"), RemoteMailboxId::new("Label_1")]);
    let (parts, _) = search(&mut session, &asking("invoice", mailboxes, None));
    let hits: Vec<&[RemoteRef]> = parts.iter().map(|part| part.hits.as_slice()).collect();
    assert_eq!(hits, [references(&[&ids[2]]), references(&[&ids[0]])]);
    let (parts, _) =
        search(&mut session, &asking("invoice", SearchArea::Mailboxes(vec![RemoteMailboxId::new("SPAM")]), None));
    assert_eq!(parts[0].hits, references(&[&ids[1]]), "found in Spam when looked for there");
}

#[test]
fn mail_since_sync_last_read_is_listed_with_the_rest() {
    let (gmail, ids) = invoices(2);
    let mut session = testing::account(&gmail).session();
    let (mut known, cursor) = synced(&mut session);
    let arrived = gmail.put(&message("ploy@example.com", "Invoice 9", "invoice-9@example.com"), &["INBOX"], at(9_000));
    // One Ore holds is found, changed since or not, and what it lacks listed.
    gmail.relabel(&ids[1], &["STARRED"], &[]);
    known.remove(&RemoteRef::new(ids[0].as_str()));

    let (parts, _) = search(&mut session, &asking("invoice", SearchArea::AllMail, Some((&known, &cursor))));
    assert_eq!(parts[0].hits, references(&[&arrived, &ids[1], &ids[0]]));
    assert_eq!(listed(&parts[0]), ["Invoice 9", "Invoice 0"]);
}

#[test]
fn under_a_cursor_this_session_didnt_write_nothing_is_listed_until_sync_reads_anew() {
    let (gmail, _) = invoices(2);
    let mut session = testing::account(&gmail).session();
    let foreign = SyncCursor::new("imap1:9:9");
    let (parts, page) =
        search(&mut session, &asking("invoice", SearchArea::AllMail, Some((&HashSet::new(), &foreign))));
    assert!(parts.is_empty());
    assert_eq!(page, SearchPage::default());
}
