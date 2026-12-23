use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use ore_core::{OutgoingAttachment, RemoteMailboxId, SyncCursor, SyncScope, SyncState};

use super::*;
use crate::Session;
use crate::graph::GraphSession;
use crate::graph::cursor::FIRST_READ;
use crate::graph::testing::{Graph, account, message, note};

const INBOX: &str = "f-inbox";

/// When mail came: `second` after a moment in December 2026.
fn at(second: i64) -> Timestamp {
    Timestamp::from_second(1_796_600_000 + second).unwrap()
}

/// Graph with `count` invoices from Ploy in the Inbox, a minute apart, the newest last, and a
/// note about lunch: the invoices' ids.
fn invoices(count: i64) -> (Arc<Graph>, Vec<String>) {
    let graph = Graph::new();
    let ids = (0..count)
        .map(|n| {
            let source =
                message("Ploy <ploy@example.com>", &format!("Invoice {n}"), &format!("invoice-{n}@example.com"));
            graph.put(&source, INBOX, at(60 * n))
        })
        .collect();
    graph.put(&message("Mika <mika@example.com>", "Lunch", "lunch@example.com"), INBOX, at(30));
    (graph, ids)
}

/// What Ore holds of `folders` once synced to the present, and how far it read each.
fn synced(session: &mut GraphSession, folders: &[&str]) -> (HashSet<RemoteRef>, HashMap<SyncScope, SyncCursor>) {
    let mut known = HashSet::new();
    let mut cursors = HashMap::new();
    for folder in folders {
        let scope = SyncScope::Mailbox(RemoteMailboxId::new(*folder));
        let mut state = SyncState::default();
        loop {
            let changes = session.sync(&scope, &state).unwrap();
            state.known.extend(changes.upserts.iter().map(|header| header.reference.clone()));
            state.progress.cursor = changes.cursor.clone().or(state.progress.cursor);
            if !changes.more() {
                break;
            }
        }
        known.extend(state.known);
        cursors.insert(scope, state.progress.cursor.unwrap());
    }
    (known, cursors)
}

fn asking(input: &str, area: SearchArea) -> ServerSearch {
    ServerSearch {
        query: SearchQuery::parse(input),
        area,
        mailboxes: Vec::new(),
        cursors: HashMap::new(),
        known: HashSet::new(),
        after: None,
        limit: 25,
        now: at(100_000),
        tz: TimeZone::UTC,
    }
}

/// One page of `search` in the mailboxes `session` lists: each part found, and where the page ended.
fn search(session: &mut GraphSession, search: &ServerSearch) -> (Vec<SearchHits>, SearchPage) {
    let search = ServerSearch { mailboxes: session.mailboxes().unwrap(), ..search.clone() };
    let mut parts = Vec::new();
    let page = session.search(&search, &mut |part| parts.push(part)).expect("Outlook answers");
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

fn pairs(input: &str, tz: &TimeZone) -> Vec<(&'static str, String)> {
    wanted(&SearchQuery::parse(input), at(0), tz).unwrap().unwrap().pairs
}

#[test]
fn a_query_is_said_in_kql_its_days_widened_to_take_in_every_time_zone() {
    let query = SearchQuery {
        clauses: vec![
            vec![Term::new("ploy@example.com", Field::From)],
            vec![Term::new("invoice", Field::Any), Term::new("receipt", Field::Any)],
            vec![Term { phrase: true, ..Term::new("lunch plans", Field::Subject) }],
            vec![Term { negated: true, ..Term::new("spam", Field::Any) }],
            vec![Term::new("report.pdf", Field::Filename)],
        ],
        after: Some(DateBound::Day(jiff::civil::date(2026, 12, 1))),
        unread: Some(true),
        flagged: Some(false),
        attachment: Some(true),
        ..SearchQuery::default()
    };
    let bangkok = TimeZone::get("Asia/Bangkok").unwrap();

    let wanted = wanted(&query, at(0), &bangkok).unwrap().unwrap();

    assert_eq!(wanted.pairs, vec![(
        "$search",
        r#""(from:ploy@example.com AND (invoice OR recipients:invoice OR attachment:invoice OR receipt OR recipients:receipt OR attachment:receipt) AND subject:\"lunch plans\" AND attachment:report.pdf AND received>=2026-11-29 AND hasAttachments:true) NOT (spam OR recipients:spam OR attachment:spam)""#
            .to_owned()
    )]);
    assert_eq!(wanted.after, Some("2026-11-30T17:00:00Z".parse().unwrap()), "checked on each hit to the second");
    assert_eq!((wanted.unread, wanted.flagged, wanted.attachment), (Some(true), Some(false), Some(true)));
    assert_eq!(pairs("before:2026-12-01", &TimeZone::UTC), vec![("$search", r#""received<2026-12-02""#.to_owned())]);
    let size = |input: &str| pairs(input, &TimeZone::UTC);
    assert_eq!(size("larger:1K smaller:2K"), vec![("$search", r#""size:1025..2047""#.to_owned())]);
    assert_eq!(size("larger:1K"), vec![("$search", r#""size:1025..4294967295""#.to_owned())]);
    assert_eq!(size("smaller:10"), vec![("$search", r#""size:0..9""#.to_owned())]);
}

#[test]
fn a_value_kql_would_read_otherwise_is_quoted() {
    assert_eq!(kql_value("o'brien", false), "o'brien");
    assert_eq!(kql_value("ploy@example.com", false), "ploy@example.com");
    assert_eq!(kql_value("ร้านอาหาร", false), "ร้านอาหาร");
    assert_eq!(kql_value("OR", false), r#"\"OR\""#);
    assert_eq!(kql_value("a:b", false), r#"\"a:b\""#);
    assert_eq!(kql_value("(x)", false), r#"\"(x)\""#);
    assert_eq!(kql_value("-minus", false), r#"\"-minus\""#);
    assert_eq!(kql_value("1..9", false), r#"\"1..9\""#);
    assert_eq!(kql_value("report*", false), r#"\"report*\""#);
    assert_eq!(kql_value(r#"say "hi" \ now"#, true), r#"\"say  hi    now\""#);
}

#[test]
fn a_query_of_only_read_and_flagged_is_listed_by_them_newest_first() {
    assert_eq!(
        pairs("is:unread is:flagged", &TimeZone::UTC),
        vec![
            (
                "$filter",
                "receivedDateTime ge 1900-01-01T00:00:00Z and isRead eq false and flag/flagStatus eq 'flagged'"
                    .to_owned()
            ),
            ("$orderby", "receivedDateTime desc".to_owned()),
        ]
    );
    assert_eq!(
        pairs("is:read is:unflagged", &TimeZone::UTC)[0].1,
        "receivedDateTime ge 1900-01-01T00:00:00Z and isRead eq true and flag/flagStatus ne 'flagged'"
    );
}

#[test]
fn a_query_asking_nothing_finds_nothing_and_words_left_out_alone_are_refused() {
    assert!(wanted(&SearchQuery::default(), at(0), &TimeZone::UTC).unwrap().is_none());
    let refused = wanted(&SearchQuery::parse("-spam"), at(0), &TimeZone::UTC);
    assert!(matches!(refused, Err(ServerError::Refused(_))));
}

#[test]
fn where_a_search_stopped_is_read_back_as_written() {
    let places = vec![
        Place { folder: None, link: None, covered: 0 },
        Place {
            folder: Some(INBOX.to_owned()),
            link: Some("https://graph.microsoft.com/next".to_owned()),
            covered: 12,
        },
    ];
    assert_eq!(read_token(&write_token(&places)), Ok(places));
    for garbled in ["gmail-search1\nx - -", "graph-search1:{", "graph-search1:[{\"folder\":1}]"] {
        assert!(matches!(read_token(&SearchToken::new(garbled)), Err(ServerError::Garbled(_))), "{garbled}");
    }
}

#[test]
fn a_search_finds_mail_newest_first_listing_only_what_ore_lacks() {
    let (graph, ids) = invoices(3);
    graph.move_to(&ids[0], "f-deleteditems");
    let mut session = account(&graph).session();
    let mut asked = asking("invoice", SearchArea::AllMail);
    asked.known = HashSet::from([RemoteRef::new(ids[2].as_str())]);

    let (parts, page) = search(&mut session, &asked);
    let [part] = parts.as_slice() else { panic!("{parts:?}") };
    assert_eq!(part.hits, references(&[&ids[2], &ids[1]]), "newest first, Deleted Items left out");
    assert_eq!(listed(part), ["Invoice 1"], "only what Ore lacks");
    assert_eq!(part.changes[0].cursor, None);
    assert_eq!(page, SearchPage::default(), "every hit given");

    let (parts, _) = search(&mut session, &ServerSearch { area: SearchArea::Anywhere, ..asked.clone() });
    assert_eq!(parts[0].hits, references(&[&ids[2], &ids[1], &ids[0]]), "Deleted Items too");
    let (parts, _) = search(&mut session, &asking("from:mika", SearchArea::AllMail));
    assert_eq!(listed(&parts[0]), ["Lunch"]);
    let (parts, page) = search(&mut session, &asking("nothing-like-it", SearchArea::AllMail));
    assert!(parts.is_empty() && page == SearchPage::default());
}

#[test]
fn a_page_lists_its_limit_of_hits_ore_lacks_and_goes_on_from_there() {
    let (graph, ids) = invoices(5);
    let mut session = account(&graph).session();
    let mut asked = asking("invoice", SearchArea::AllMail);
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
fn hits_ore_holds_cost_nothing_and_mail_older_than_sync_read_is_listed() {
    let (graph, ids) = invoices(FIRST_READ as i64 + 5);
    let mut session = account(&graph).session();
    let (known, cursors) = synced(&mut session, &[INBOX]);
    let mut asked = ServerSearch { known, cursors, limit: 2, ..asking("invoice", SearchArea::AllMail) };

    let (parts, page) = search(&mut session, &asked);
    assert_eq!(parts[0].hits.len(), FIRST_READ + 2);
    assert_eq!(listed(&parts[0]), ["Invoice 4", "Invoice 3"]);
    assert_eq!(page.frontier, reached(&ids[3]));
    asked.after = page.next;
    let (parts, page) = search(&mut session, &asked);
    assert_eq!(parts[0].hits, references(&[&ids[2], &ids[1]]));
    asked.after = page.next;
    let (parts, page) = search(&mut session, &asked);
    assert_eq!(parts[0].hits, references(&[&ids[0]]));
    assert_eq!(page.next, None);
}

/// Whether it came since, or was moved there or passed over, only sync can say: here it is mail that is
/// there, and would be missing.
#[test]
fn mail_ore_lacks_of_what_sync_has_read_is_found_too() {
    let (graph, ids) = invoices(2);
    let mut session = account(&graph).session();
    let (known, cursors) = synced(&mut session, &[INBOX]);
    let arrived = graph.put(&message("ploy@example.com", "Invoice 9", "invoice-9@example.com"), INBOX, at(9_000));
    let asked = ServerSearch { known, cursors, ..asking("invoice", SearchArea::AllMail) };

    let (parts, _) = search(&mut session, &asked);

    assert_eq!(parts[0].hits, references(&[&arrived, &ids[1], &ids[0]]));
    assert_eq!(listed(&parts[0]), ["Invoice 9"]);
}

/// The worker that searches keeps its session: the folders are those the search was asked with.
#[test]
fn mail_in_a_folder_made_after_the_first_search_is_found_and_in_one_deleted_isnt() {
    let (graph, ids) = invoices(3);
    graph.folder("f-old", "Old", "f-msgfolderroot");
    graph.move_to(&ids[0], "f-old");
    let mut session = account(&graph).session();
    let all = |session: &mut GraphSession| {
        let (parts, _) = search(session, &asking("invoice", SearchArea::AllMail));
        parts[0].hits.clone()
    };
    assert_eq!(all(&mut session), references(&[&ids[2], &ids[1], &ids[0]]));

    graph.folder("f-paid", "Paid", "f-msgfolderroot");
    graph.move_to(&ids[1], "f-paid");
    graph.move_folder("f-old", "f-deleteditems");
    assert_eq!(all(&mut session), references(&[&ids[2], &ids[1]]), "Deleted Items left out, with what is in it");
}

#[test]
fn a_search_in_mailboxes_looks_in_each_folder_apart() {
    let (graph, ids) = invoices(3);
    graph.folder("f-paid", "Paid", "f-inbox");
    graph.move_to(&ids[0], "f-paid");
    graph.move_to(&ids[1], "f-junkemail");
    let mut session = account(&graph).session();
    let folders =
        |names: &[&str]| SearchArea::Mailboxes(names.iter().map(|name| RemoteMailboxId::new(*name)).collect());

    let (parts, _) = search(&mut session, &asking("invoice", folders(&[INBOX, "f-paid"])));
    let hits: Vec<&[RemoteRef]> = parts.iter().map(|part| part.hits.as_slice()).collect();
    assert_eq!(hits, [references(&[&ids[2]]), references(&[&ids[0]])]);

    let (parts, _) = search(&mut session, &asking("invoice", folders(&["f-junkemail"])));
    assert_eq!(parts[0].hits, references(&[&ids[1]]), "found in Junk when looked for there");
    let (parts, page) = search(&mut session, &asking("invoice", folders(&["f-gone"])));
    assert!(parts.is_empty() && page == SearchPage::default(), "a folder gone has no hits");
}

#[test]
fn mail_in_folders_ore_doesnt_show_is_no_hit() {
    let (graph, ids) = invoices(2);
    graph.move_to(&ids[0], "f-outbox");
    let mut session = account(&graph).session();

    let (parts, _) = search(&mut session, &asking("invoice", SearchArea::Anywhere));

    assert_eq!(parts[0].hits, references(&[&ids[1]]));
}

#[test]
fn a_word_is_found_in_who_mail_is_to_and_what_its_files_are_called() {
    let graph = Graph::new();
    let quotation = OutgoingAttachment {
        name: "ใบเสนอราคา Siam-Cement.pdf".to_owned(),
        mime_type: "application/pdf".to_owned(),
        data: Arc::from(&b"%PDF-1.7"[..]),
    };
    let id = graph.put(&note(vec![quotation]).bytes(), INBOX, at(0));
    let mut session = account(&graph).session();
    for (input, found) in [
        ("ploy", true),
        ("ใบเสนอราคา", true),
        ("siam-cement", true),
        ("receipt OR siam-cement", true),
        ("lunch -siam-cement", false),
        ("mika", false),
    ] {
        let (parts, _) = search(&mut session, &asking(input, SearchArea::AllMail));
        let hits: Vec<RemoteRef> = parts.into_iter().flat_map(|part| part.hits).collect();
        assert_eq!(hits, if found { references(&[&id]) } else { Vec::new() }, "{input:?}");
    }
}

#[test]
fn whether_mail_is_read_or_flagged_is_checked_on_each_hit() {
    let (graph, ids) = invoices(3);
    graph.set_read(&ids[1], true);
    graph.set_flagged(&ids[0], true);
    let mut session = account(&graph).session();

    let (parts, _) = search(&mut session, &asking("invoice is:unread", SearchArea::AllMail));
    assert_eq!(parts[0].hits, references(&[&ids[2], &ids[0]]));
    let (parts, _) = search(&mut session, &asking("is:flagged", SearchArea::AllMail));
    assert_eq!(parts[0].hits, references(&[&ids[0]]));
    let (parts, _) = search(&mut session, &asking("is:read", SearchArea::AllMail));
    assert_eq!(parts[0].hits, references(&[&ids[1]]));
}

#[test]
fn the_days_a_query_names_are_checked_to_the_second_in_its_time_zone() {
    let graph = Graph::new();
    let instant = |at: &str| at.parse::<Timestamp>().unwrap();
    // 2 December, 06:00 in Bangkok; and 30 November, 23:00 there.
    let inside = graph.put(&message("ploy@example.com", "Invoice A", "a@x"), INBOX, instant("2026-12-01T23:00:00Z"));
    graph.put(&message("ploy@example.com", "Invoice B", "b@x"), INBOX, instant("2026-11-30T16:00:00Z"));
    let mut session = account(&graph).session();
    let mut asked = asking("invoice after:2026-12-01", SearchArea::AllMail);
    asked.tz = TimeZone::get("Asia/Bangkok").unwrap();

    let (parts, _) = search(&mut session, &asked);

    assert_eq!(parts[0].hits, references(&[&inside]));
}

#[test]
fn a_mailing_list_is_refused_as_kql_has_no_word_for_it() {
    for input in ["list:rust", "invoice -list:rust", "invoice OR list:rust"] {
        let refused = wanted(&SearchQuery::parse(input), at(0), &TimeZone::UTC);
        assert!(matches!(refused, Err(ServerError::Refused(_))), "{input:?}");
    }
}
