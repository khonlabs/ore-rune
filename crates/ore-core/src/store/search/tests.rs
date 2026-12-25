use std::collections::{HashMap, HashSet};

use jiff::tz::TimeZone;

use super::{PART, those_that};
use crate::search::BodyTexts;
use crate::server_search::{PAGE, Reached, SearchArea, SearchHits, ServerHits};
use crate::store::sync::tests::{
    HOME, WORK, at, header, home_listing, inbox, mailbox, name, named, reference, store, upserts, work_listing,
};
use crate::{
    Action, Address, Category, ChangeSet, Cursors, Flags, Header, MailIntent, MailStore, MailboxRole, MessageId,
    Reading, RemoteMailbox, Scope, SearchQuery, SearchToken, SyncCursor, SyncScope, fixture,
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
fn mail_from_me_is_what_the_person_sent_from_any_address_of_theirs() {
    let store = fixture::demo();
    let query = store.read_search("from:me");
    let found =
        store.search(&query, Scope::AllMail, at(1_000), &TimeZone::UTC, &BodyTexts::default(), ServerHits::default());
    let mine =
        |id: &MessageId| store.message(*id).is_some_and(|m| store.accounts().iter().any(|a| a.owns(&m.from.email)));
    let sent: Vec<MessageId> = store.messages_in(Scope::AllMail).into_iter().filter(mine).collect();
    assert!(!sent.is_empty());
    assert_eq!(found, sent);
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
    assert_eq!(page.known.iter().cloned().collect::<HashSet<_>>(), known);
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
    let hits = store.take_hits(HOME, &Cursors::new(), found).unwrap();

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
    assert!(store.take_hits(HOME, &Cursors::new(), found).is_err());
    assert_eq!(store.message_named(HOME, &reference("odd-1")), None);
}

#[test]
fn a_pages_frontier_is_the_newest_of_how_far_back_it_looked_in_each_part() {
    let store = filed();
    let hits = ["in-1", "ar-1", "gone"].map(|name| Reached::Hit(reference(name)));
    assert_eq!(store.search_frontier(HOME, &hits), Some(at(30)));
    assert_eq!(store.search_frontier(HOME, &[hits[0].clone(), Reached::Mail(at(15))]), Some(at(15)));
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

/// `remote` filed in `mailbox` at `seconds`, in the conversation about the budget: answering the
/// last of `earlier`, the messages before it, by their names.
fn about_budget(remote: &str, mailbox: &str, seconds: i64, earlier: &[&str]) -> Header {
    let references: Vec<String> = earlier.iter().map(|name| format!("<{name}@example.com>")).collect();
    Header {
        subject: "Re: Budget".to_owned(),
        in_reply_to: references.last().cloned(),
        references,
        ..header(remote, &[mailbox], seconds)
    }
}

/// HOME with two answers about the budget in its Inbox, read on to "A", whose first message is on
/// its server alone, and a message about something else.
fn answered() -> MailStore {
    let mut store = store();
    let headers = vec![
        about_budget("2", "INBOX", 20, &["1"]),
        about_budget("3", "INBOX", 30, &["1", "2"]),
        header("other", &["INBOX"], 40),
    ];
    store.apply_changes(HOME, ChangeSet { cursor: Some(SyncCursor::new("A")), ..upserts(inbox(), headers) }).unwrap();
    store
}

#[test]
fn the_rest_of_a_conversation_is_asked_for_by_the_ids_it_names_oldest_first_each_once() {
    let store = answered();
    let three = named(&store, HOME, "3");
    let (account, thread, search) = store.thread_search(three).unwrap();
    assert_eq!(account, HOME);
    assert_eq!(thread, store.message(three).unwrap().thread);
    assert_eq!(store.thread_search(named(&store, HOME, "2")).map(|(_, thread, _)| thread), Some(thread));
    assert_eq!(search.hint, None, "IMAP has no id of its own for it");
    assert_eq!(search.message_ids, ["1@example.com", "2@example.com", "3@example.com"]);
    let known: HashSet<_> = search.known.iter().cloned().collect();
    assert_eq!(known, HashSet::from([reference("2"), reference("3"), reference("other")]));
    assert_eq!(search.cursors, HashMap::from([(inbox(), SyncCursor::new("A"))]));
    let listed: HashSet<_> = home_listing().into_iter().map(|mailbox| mailbox.id).collect();
    assert_eq!(search.mailboxes.into_iter().map(|mailbox| mailbox.id).collect::<HashSet<_>>(), listed);
}

#[test]
fn a_conversation_is_asked_for_by_its_servers_own_id_where_one_of_its_messages_carries_it() {
    let mut store = store();
    let unnamed =
        Header { message_id: None, thread_hint: Some("thread-7".to_owned()), ..header("w-1", &["INBOX"], 10) };
    let changes = ChangeSet { cursor: Some(SyncCursor::new("W")), ..upserts(SyncScope::Account, vec![unnamed]) };
    store.apply_changes(WORK, changes).unwrap();

    let (_, _, search) = store.thread_search(named(&store, WORK, "w-1")).unwrap();
    assert_eq!(search.hint.as_deref(), Some("thread-7"));
    assert!(search.message_ids.is_empty());
}

#[test]
fn nothing_is_asked_for_a_conversation_that_carries_nothing_to_find_it_by() {
    let mut store = store();
    let unnamed = Header { message_id: None, ..header("1", &["INBOX"], 10) };
    store
        .apply_changes(HOME, ChangeSet { cursor: Some(SyncCursor::new("A")), ..upserts(inbox(), vec![unnamed]) })
        .unwrap();
    assert_eq!(store.thread_search(named(&store, HOME, "1")), None);
    assert_eq!(store.thread_search(MessageId(999)), None, "a message not here");
}

#[test]
fn nothing_is_asked_once_sync_has_read_every_mailbox_but_trash_and_junk_back_to_its_oldest_message() {
    let mut store = answered();
    let three = named(&store, HOME, "3");
    let oldest =
        ChangeSet { cursor: Some(SyncCursor::new("A-oldest")), reached_end: true, ..ChangeSet::older(inbox()) };
    store.apply_changes(HOME, oldest).unwrap();
    assert_eq!(store.thread_search(three), None, "the server keeps nothing older than Ore holds");

    let trash = ChangeSet { cursor: Some(SyncCursor::new("T")), ..ChangeSet::new(SyncScope::Mailbox(name("Trash"))) };
    store.apply_changes(HOME, trash).unwrap();
    assert_eq!(store.thread_search(three), None, "older mail in Trash is no part of a conversation shown");

    let archive =
        ChangeSet { cursor: Some(SyncCursor::new("R")), ..ChangeSet::new(SyncScope::Mailbox(name("Archive"))) };
    store.apply_changes(HOME, archive).unwrap();
    assert!(store.thread_search(three).is_some(), "the Archive may keep older mail");
}

#[test]
fn what_a_server_has_of_a_conversation_joins_it_here() {
    let mut store = answered();
    let three = named(&store, HOME, "3");
    let found = vec![upserts(SyncScope::Mailbox(name("Archive")), vec![about_budget("1", "Archive", 10, &[])])];
    let inserted = store.take_thread(HOME, &Cursors::new(), found).unwrap();
    let one = named(&store, HOME, "1");
    assert_eq!(inserted, [one]);
    assert_eq!(store.conversation(three), [one, named(&store, HOME, "2"), three]);
    assert_eq!(store.take_thread(HOME, &Cursors::new(), Vec::new()).unwrap(), [], "nothing found, nothing new");

    let unlisted = vec![upserts(SyncScope::Mailbox(name("Elsewhere")), vec![header("4", &["Elsewhere"], 40)])];
    assert!(
        store.take_thread(HOME, &Cursors::new(), unlisted).is_err(),
        "a mailbox the server hasn't listed is refused"
    );
}

#[test]
fn a_label_is_searched_where_it_is_kept() {
    let mut store = filed();
    store.apply_changes(HOME, upserts(inbox(), vec![header("pr-1", &["INBOX", "Projects"], 50)])).unwrap();
    let pr_1 = named(&store, HOME, "pr-1");
    let servers = ServerHits::default();

    assert_eq!(search(&store, "label:projects", Scope::AllInboxes, servers), vec![pr_1]);
    assert_eq!(search(&store, "in:PROJECTS", Scope::AllInboxes, servers), vec![pr_1], "in: reads it as a label");
    assert!(search(&store, "label:receipts", Scope::AllMail, servers).is_empty(), "no label of that name");
    assert_eq!(search(&store, "label:inbox", Scope::AllMail, servers).len(), 3, "Inbox is a place of Gmail's own");

    let area = |input: &str| store.search_area(HOME, &query(input), Scope::AllInboxes).map(|(area, _)| area);
    assert_eq!(area("invoice label:projects"), Some(SearchArea::Mailboxes(vec![name("Projects")])));
    assert_eq!(area("invoice label:receipts"), None, "nowhere on the server to look");
}

/// HOME, which marks no importance and sorts no mail itself, with one message of each kind in its
/// Inbox, and WORK, a Gmail account, with one it marks important and one it doesn't.
fn kinds() -> MailStore {
    let mut store = store();
    let of = |remote: &str, from: &str, category: Category, seconds: i64| Header {
        from: Address::new("", from),
        category,
        ..header(remote, &["INBOX"], seconds)
    };
    let headers = vec![
        of("ploy", "ploy@example.com", Category::Primary, 10),
        of("deal", "deals@shop.example", Category::Promotions, 20),
        of("bill", "billing@power.example", Category::Updates, 30),
    ];
    store.apply_changes(HOME, upserts(inbox(), headers)).unwrap();
    let important = RemoteMailbox::new(name("IMPORTANT"), MailboxRole::Important, "IMPORTANT");
    store.replace_mailboxes(WORK, work_listing().into_iter().chain([important]).collect()).unwrap();
    let marked = header("marked", &["INBOX", "IMPORTANT"], 40);
    store.apply_changes(WORK, upserts(SyncScope::Account, vec![marked, header("plain", &["INBOX"], 50)])).unwrap();
    store
}

#[test]
fn a_category_finds_the_mail_under_it_where_the_person_sorted_it() {
    let mut store = kinds();
    let find = |store: &MailStore, input: &str| search(store, input, Scope::AllMail, ServerHits::default());
    let [ploy, deal, bill] = ["ploy", "deal", "bill"].map(|remote| named(&store, HOME, remote));

    assert_eq!(find(&store, "category:promotions"), [deal]);
    assert_eq!(find(&store, "category:promotions OR category:updates"), [bill, deal]);
    assert!(!find(&store, "-category:promotions").contains(&deal));

    store.apply(&MailIntent::one(Action::Sort(Category::Promotions), ploy), at(100)).unwrap();
    assert_eq!(find(&store, "category:promotions"), [deal, ploy], "the person has the last word");
    let hits = ServerHits { hits: &[bill], frontier: None };
    assert_eq!(search(&store, "category:promotions", Scope::AllMail, hits), [deal, ploy], "over a server's too");
}

#[test]
fn important_muted_and_snoozed_mail_is_found() {
    let mut store = kinds();
    let find = |store: &MailStore, input: &str| search(store, input, Scope::AllInboxes, ServerHits::default());
    let (marked, ploy, deal) =
        (named(&store, WORK, "marked"), named(&store, HOME, "ploy"), named(&store, HOME, "deal"));

    assert_eq!(find(&store, "is:important"), [marked]);
    assert_eq!(find(&store, "in:important"), [marked]);
    assert_eq!(find(&store, "-is:important").len(), 4, "mail of an account that marks none isn't important");

    store.apply(&MailIntent::one(Action::Mute(true), ploy), at(100)).unwrap();
    store.apply(&MailIntent::one(Action::Snooze { until: at(9_000) }, deal), at(100)).unwrap();
    assert_eq!(search(&store, "is:muted", Scope::AllMail, ServerHits::default()), [ploy]);
    assert!(!search(&store, "-is:muted", Scope::AllMail, ServerHits::default()).contains(&ploy));
    assert_eq!(find(&store, "in:snoozed"), [deal], "wherever the search started from");
    assert!(find(&store, "in:snoozed from:ploy").is_empty());
}

#[test]
fn each_server_is_asked_only_what_it_can_judge() {
    let store = kinds();
    let asked = |account, input: &str| store.search_area(account, &query(input), Scope::AllMail).map(|(_, q)| q);

    assert_eq!(
        asked(WORK, "invoice category:social is:important"),
        Some(query("invoice category:social is:important"))
    );
    assert_eq!(asked(HOME, "invoice category:social"), Some(query("invoice")), "Ore judges its hits' category");
    assert_eq!(asked(HOME, "invoice -is:important"), Some(query("invoice")));
    assert_eq!(asked(HOME, "invoice is:important"), None, "it marks none");
    assert_eq!(asked(HOME, "category:social"), None, "nothing is left to ask");
    assert_eq!(asked(WORK, "invoice -is:muted"), Some(query("invoice")));
    for input in ["invoice is:muted", "invoice in:snoozed", "category:social category:updates"] {
        assert_eq!(asked(WORK, input), None, "{input:?}: no server has any");
    }
}

#[test]
fn what_many_threads_find_stays_in_order() {
    let ids: Vec<MessageId> = (0..5 * PART as u64 + 3).rev().map(MessageId).collect();
    let even = |id: MessageId| id.0.is_multiple_of(2);
    let found = those_that(&ids, even);
    assert_eq!(found, ids.into_iter().filter(|&id| even(id)).collect::<Vec<_>>());
}

#[test]
fn a_query_that_narrows_another_finds_nothing_the_other_did_not() {
    let store = fixture::plenty(600);
    let everything = store.messages_in(Scope::AllMail);
    let mut bodies = BodyTexts::default();
    everything.iter().for_each(|id| bodies.insert(*id, &store.message(*id).unwrap().preview));
    let typed = "b|bu|budget|budget r|budget review|budget review notes|\"budget\"|\"budget review\"|-budget|review -budget|\
        budget OR notes|notes|from:p|from:person1|from:person12|to:nok|subject:launch|subject:\"launch notes\"|filename:n|\
        filename:notes|filename:notes-1|ประ|ประชุม|งาน|ตารางงาน|\"ใบแจ้งหนี้ budget\"|is:unread|budget is:unread|\
        budget is:unread from:person1|has:attachment|has:attachment budget|larger:10K|budget in:inbox|budget review in:inbox";
    let queries: Vec<SearchQuery> = typed.split('|').map(|typed| query(typed.trim())).collect();
    let find = |query: &SearchQuery, among: &[MessageId]| {
        store.search_among(among, query, at(1_000), &TimeZone::UTC, &bodies, ServerHits::default())
    };
    let all: Vec<Vec<MessageId>> =
        queries.iter().map(|query| find(query, &store.looked_in(query, Scope::AllMail))).collect();
    let mut narrowed = 0;
    for (earlier, found) in queries.iter().zip(&all) {
        for (query, whole) in queries.iter().zip(&all).filter(|(query, _)| query.narrows(earlier)) {
            assert_eq!(find(query, found), *whole, "{query:?} among what {earlier:?} found");
            narrowed += 1;
        }
    }
    assert!(narrowed > 2 * queries.len(), "beside each of itself: {narrowed}");
}
