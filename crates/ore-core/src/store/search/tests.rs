use std::collections::{HashMap, HashSet};

use jiff::tz::TimeZone;

use crate::search::BodyTexts;
use crate::server_search::{PAGE, SearchArea, SearchHits, ServerHits};
use crate::store::sync::tests::{HOME, WORK, at, header, inbox, mailbox, name, named, reference, store, upserts};
use crate::{
    ChangeSet, Flags, MailStore, MailboxRole, MessageId, Reading, Scope, SearchQuery, SearchToken, SyncCursor,
    SyncScope,
};

fn query(input: &str) -> SearchQuery {
    SearchQuery::parse(input)
}

/// HOME with mail in its Inbox and Archive, and in Trash, each message from Ploy.
fn filed() -> MailStore {
    let mut store = store();
    let headers = vec![
        header("in-1", &["INBOX"], 10),
        header("in-2", &["INBOX"], 20),
        header("ar-1", &["Archive"], 30),
        header("tr-1", &["Trash"], 40),
    ];
    store.apply_changes(HOME, upserts(inbox(), headers)).unwrap();
    store
}

fn search(store: &MailStore, input: &str, scope: Scope, servers: ServerHits<'_>) -> Vec<MessageId> {
    store.search(&query(input), scope, at(1_000), &TimeZone::UTC, &BodyTexts::default(), servers)
}

#[test]
fn a_search_looks_on_each_server_where_it_looks_here() {
    let store = filed();
    let invoice = query("invoice");
    let area = |q: &SearchQuery, scope| store.search_area(HOME, q, scope).map(|(area, _)| area);
    let inbox_mailbox = mailbox(&store, HOME, "INBOX");

    assert_eq!(area(&invoice, Scope::AllMail), Some(SearchArea::AllMail));
    assert_eq!(area(&invoice, Scope::AllInboxes), Some(SearchArea::Mailboxes(vec![name("INBOX")])));
    assert_eq!(area(&invoice, Scope::Mailbox(inbox_mailbox)), Some(SearchArea::Mailboxes(vec![name("INBOX")])));
    assert_eq!(area(&invoice, Scope::AllSent), None, "HOME's server lists no Sent");
    assert_eq!(area(&query("invoice in:trash"), Scope::AllInboxes), Some(SearchArea::Mailboxes(vec![name("Trash")])));
    assert_eq!(area(&query("invoice in:anywhere"), Scope::AllInboxes), Some(SearchArea::Anywhere));
    assert_eq!(
        area(&invoice, Scope::Mailbox(mailbox(&store, WORK, "INBOX"))),
        None,
        "another account's mailbox is nowhere on HOME's server"
    );
}

#[test]
fn a_search_from_flagged_asks_the_servers_for_flagged_mail() {
    let store = filed();
    let (area, sent) = store.search_area(HOME, &query("invoice"), Scope::Flagged).unwrap();
    assert_eq!(area, SearchArea::AllMail);
    assert_eq!(sent.flagged, Some(true));
    let (_, sent) = store.search_area(HOME, &query("invoice is:unflagged"), Scope::Flagged).unwrap();
    assert_eq!(sent.flagged, Some(false), "what the person typed stands");
}

#[test]
fn a_page_asked_of_a_server_carries_what_ore_holds_and_how_far_sync_read() {
    let mut store = filed();
    let read = ChangeSet { cursor: Some(SyncCursor::new("7:42")), ..ChangeSet::new(inbox()) };
    store.apply_changes(HOME, read).unwrap();
    let after = Some(SearchToken::new("page-2"));

    let page = store.server_search(HOME, &query("invoice"), Scope::AllMail, after.clone(), at(1_000), &TimeZone::UTC);
    let page = page.unwrap();
    assert_eq!(page.area, SearchArea::AllMail);
    assert_eq!(page.after, after);
    assert_eq!(page.limit, PAGE);
    assert_eq!(page.cursors, HashMap::from([(inbox(), SyncCursor::new("7:42"))]));
    let known: HashSet<_> = ["in-1", "in-2", "ar-1", "tr-1"].map(reference).into_iter().collect();
    assert_eq!(page.known, known);
    let mut listed: Vec<_> = page.mailboxes.iter().map(|m| (m.id.as_str(), m.role)).collect();
    listed.sort_unstable_by_key(|(id, _)| *id);
    let expected = [
        ("Archive", MailboxRole::Archive),
        ("Drafts", MailboxRole::Drafts),
        ("INBOX", MailboxRole::Inbox),
        ("Junk", MailboxRole::Junk),
        ("Projects", MailboxRole::Custom),
        ("Trash", MailboxRole::Trash),
    ];
    assert_eq!(listed, expected, "each with what it is for, as the store keeps it");
    assert!(store.server_search(HOME, &query("x"), Scope::AllSent, None, at(0), &TimeZone::UTC).is_none());
}

#[test]
fn hits_a_server_found_are_kept_without_moving_sync_on_and_none_arrived() {
    let mut store = filed();
    let read = ChangeSet {
        cursor: Some(SyncCursor::new("7:42")),
        reading: Reading::On { more: false },
        ..ChangeSet::new(inbox())
    };
    store.apply_changes(HOME, read).unwrap();
    store.take_changes();
    let progress = store.sync_state(HOME, &inbox()).progress;

    let found = SearchHits {
        hits: vec![reference("in-2"), reference("old-1")],
        changes: vec![upserts(inbox(), vec![header("old-1", &["INBOX"], 5)])],
    };
    let hits = store.take_hits(HOME, found).unwrap();

    assert_eq!(hits, vec![named(&store, HOME, "in-2"), named(&store, HOME, "old-1")]);
    assert_eq!(store.sync_state(HOME, &inbox()).progress, progress, "sync reads on from where it was");
    let old = named(&store, HOME, "old-1");
    assert!(store.take_changes().messages().any(|m| m.id == old), "kept on disk too");
}

#[test]
fn hits_naming_a_mailbox_the_server_hasnt_listed_are_refused() {
    let mut store = filed();
    let found = SearchHits {
        hits: vec![reference("odd-1")],
        changes: vec![upserts(SyncScope::Mailbox(name("Nowhere")), vec![header("odd-1", &["Nowhere"], 5)])],
    };
    assert!(store.take_hits(HOME, found).is_err());
    assert_eq!(store.message_named(HOME, &reference("odd-1")), None);
}

#[test]
fn a_pages_frontier_is_the_newest_of_its_parts_oldest_hits() {
    let store = filed();
    let frontier = [reference("in-1"), reference("ar-1"), reference("gone")];
    assert_eq!(store.search_frontier(HOME, &frontier), Some(at(30)));
    assert_eq!(store.search_frontier(HOME, &[]), None);
}

#[test]
fn a_servers_hit_shows_though_its_words_arent_here_while_it_is_where_the_search_looks() {
    let store = filed();
    let (in_1, ar_1, tr_1) = (named(&store, HOME, "in-1"), named(&store, HOME, "ar-1"), named(&store, HOME, "tr-1"));
    assert!(search(&store, "quarterly", Scope::AllMail, ServerHits::default()).is_empty());

    let hits = [in_1, ar_1, tr_1];
    let servers = ServerHits { hits: &hits, frontier: None };
    assert_eq!(search(&store, "quarterly", Scope::AllMail, servers), vec![ar_1, in_1], "newest first, Trash left out");
    assert_eq!(search(&store, "quarterly in:trash", Scope::AllMail, servers), vec![tr_1]);
}

#[test]
fn a_servers_hit_that_no_longer_meets_the_query_is_left_out() {
    let mut store = filed();
    let in_1 = named(&store, HOME, "in-1");
    let seen = ChangeSet { flags: vec![(reference("in-1"), Flags::SEEN)], ..ChangeSet::new(inbox()) };
    store.apply_changes(HOME, seen).unwrap();

    let servers = ServerHits { hits: &[in_1], frontier: None };
    assert!(search(&store, "quarterly is:unread", Scope::AllMail, servers).is_empty());
    assert_eq!(search(&store, "quarterly is:read", Scope::AllMail, servers), vec![in_1]);
}

#[test]
fn mail_older_than_the_frontier_is_held_back_whatever_found_it() {
    let store = filed();
    let (in_1, in_2, ar_1) = (named(&store, HOME, "in-1"), named(&store, HOME, "in-2"), named(&store, HOME, "ar-1"));
    let servers = ServerHits { hits: &[in_1], frontier: Some(at(20)) };
    assert_eq!(search(&store, "ploy", Scope::AllMail, servers), vec![ar_1, in_2], "in-1 waits for the next page");
    let everything = ServerHits { hits: &[in_1], frontier: None };
    assert_eq!(search(&store, "ploy", Scope::AllMail, everything), vec![ar_1, in_2, in_1]);
}
