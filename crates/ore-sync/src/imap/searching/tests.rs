use std::collections::HashMap;

use ore_core::server_search::SearchArea;
use ore_core::{
    Reached, RemoteRef, SearchHits, SearchPage, SearchQuery, SearchToken, ServerError, ServerSearch, SyncScope,
    TimeZone, Timestamp,
};

use crate::Session;
use crate::imap::testing::{Held, TestServer, mailbox, named, scope};
use crate::session::known;

/// A plain message from Ploy about `subject`, saying `says`.
pub(super) fn mail(subject: &str, says: &str) -> String {
    format!(
        "From: Ploy <ploy@example.com>\r\nTo: Me <me@example.com>\r\nSubject: {subject}\r\n\
         Date: Tue, 1 Jan 2030 09:00:00 +0000\r\nMessage-ID: <{subject}@example.com>\r\n\
         Content-Type: text/plain; charset=utf-8\r\n\r\n{says}\r\n"
    )
}

/// The page of a search for `input` in `area` that starts `after`, given what `held` holds of
/// each mailbox it names, the server listing what it lists.
pub(in crate::imap) fn asking(
    session: &mut impl Session,
    input: &str,
    area: SearchArea,
    held: &[(&str, &Held)],
    after: Option<SearchToken>,
    limit: usize,
) -> ServerSearch {
    let cursors: HashMap<SyncScope, _> =
        held.iter().filter_map(|(name, held)| Some((scope(name), held.state.progress.cursor.clone()?))).collect();
    let known = known(held.iter().flat_map(|(_, held)| held.state.known.iter().cloned()));
    ServerSearch {
        query: SearchQuery::parse(input),
        area,
        mailboxes: session.mailboxes().unwrap(),
        cursors,
        known,
        after,
        limit,
        now: Timestamp::from_second(1_900_000_000).unwrap(),
        tz: TimeZone::UTC,
    }
}

/// One page of `search`: each part found, and where the page ended.
pub(in crate::imap) fn search(session: &mut impl Session, search: &ServerSearch) -> (Vec<SearchHits>, SearchPage) {
    let mut parts = Vec::new();
    let page = session.search(search, &mut |part| parts.push(part)).expect("the server answers");
    (parts, page)
}

pub(in crate::imap) fn listed(part: &SearchHits) -> Vec<String> {
    part.changes.iter().flat_map(|changes| changes.upserts.iter().map(|header| header.subject.clone())).collect()
}

#[test]
fn a_search_finds_mail_mailbox_by_mailbox_newest_first_listing_only_what_ore_lacks() {
    let server = TestServer::new();
    for n in 1..=3 {
        server.deliver("INBOX", &mail(&format!("Invoice {n}"), "Please pay."), &[]);
    }
    server.deliver("INBOX", &mail("Lunch", "Noodles?"), &[]);
    server.deliver("Archive", &mail("Old receipt", "The invoice, paid."), &[]);
    server.deliver("Trash", &mail("Spam invoice", "Pay now!"), &[]);
    let mut session = server.session();
    let mut inbox = Held::default();
    inbox.sync_through(&mut session, &scope("INBOX"));
    server.take_commands();

    let asked = asking(&mut session, "invoice", SearchArea::AllMail, &[("INBOX", &inbox)], None, 25);
    let (parts, page) = search(&mut session, &asked);

    let validity = |name| server.validity(name);
    let inbox_hits: Vec<RemoteRef> = [3, 2, 1].map(|uid| named("INBOX", validity("INBOX"), uid)).into();
    assert_eq!(parts.len(), 2, "Trash isn’t All Mail: {parts:?}");
    assert_eq!(parts[0].hits, inbox_hits, "newest first");
    assert!(parts[0].changes.is_empty(), "Ore holds them all");
    assert_eq!(parts[1].hits, vec![named("Archive", validity("Archive"), 1)]);
    assert_eq!(listed(&parts[1]), ["Old receipt"], "found by what its body says");
    assert_eq!(parts[1].changes[0].cursor, None, "a search moves no mailbox on");
    assert_eq!(page, SearchPage::default(), "every hit given");
    let fetches = server.take_commands().into_iter().filter(|c| c.starts_with("UID FETCH")).count();
    assert!(fetches > 0 && fetches <= 2, "only the Archive’s hit is listed");
}

#[test]
fn a_page_lists_its_limit_of_new_hits_and_the_next_goes_on_below_them() {
    let server = TestServer::new();
    for n in 1..=5 {
        server.deliver("Archive", &mail(&format!("Invoice {n}"), "Please pay."), &[]);
    }
    let mut session = server.session();
    let validity = server.validity("Archive");
    let mut pages = Vec::new();
    let mut after = None;
    loop {
        let asked = asking(&mut session, "invoice", SearchArea::Mailboxes(vec![mailbox("Archive")]), &[], after, 2);
        let (parts, page) = search(&mut session, &asked);
        pages.push((parts.iter().map(|part| part.hits.clone()).collect::<Vec<_>>(), page.frontier.clone()));
        after = page.next;
        if after.is_none() {
            break;
        }
    }
    let hits = |uids: &[u32]| uids.iter().map(|&uid| named("Archive", validity, uid)).collect::<Vec<_>>();
    let to = |uid| vec![Reached::Hit(named("Archive", validity, uid))];
    assert_eq!(
        pages,
        vec![(vec![hits(&[5, 4])], to(4)), (vec![hits(&[3, 2])], to(2)), (vec![hits(&[1])], Vec::new())],
        "newest first, each page below the last"
    );
}

#[test]
fn hits_ore_holds_cost_nothing_and_count_in_beside_the_new() {
    let server = TestServer::new();
    for n in 1..=4 {
        server.deliver("INBOX", &mail(&format!("Invoice {n}"), "Please pay."), &[]);
    }
    let mut session = server.session();
    let mut inbox = Held::default();
    inbox.sync_through(&mut session, &scope("INBOX"));
    let asked = asking(&mut session, "invoice", SearchArea::AllMail, &[("INBOX", &inbox)], None, 1);
    let (parts, page) = search(&mut session, &asked);
    assert_eq!(parts[0].hits.len(), 4, "a page’s limit counts only what Ore lacks");
    assert_eq!(page.next, None);
}

#[test]
fn mail_sync_is_yet_to_read_is_left_to_it_and_a_renumbered_mailbox_until_sync_reads_it_anew() {
    let server = TestServer::new();
    server.deliver("INBOX", &mail("Invoice 1", "Please pay."), &[]);
    server.deliver("Archive", &mail("Invoice 2", "Please pay."), &[]);
    let mut session = server.session();
    let (mut inbox, mut archive) = (Held::default(), Held::default());
    inbox.sync_through(&mut session, &scope("INBOX"));
    archive.sync_through(&mut session, &scope("Archive"));
    server.deliver("INBOX", &mail("Invoice 3", "Arrived since."), &[]);
    server.renumber("Archive");

    let held = [("INBOX", &inbox), ("Archive", &archive)];
    let asked = asking(&mut session, "invoice", SearchArea::AllMail, &held, None, 25);
    let (parts, _) = search(&mut session, &asked);
    assert_eq!(parts.len(), 1, "{parts:?}");
    assert_eq!(parts[0].hits, vec![named("INBOX", server.validity("INBOX"), 1)], "new mail is sync’s to bring");
}

#[test]
fn what_the_person_typed_reaches_the_server_as_its_keys() {
    let server = TestServer::new();
    server.deliver("INBOX", &mail("ใบแจ้งหนี้", "Please pay."), &[]);
    let mut session = server.session();
    let inbox = SearchArea::Mailboxes(vec![mailbox("INBOX")]);

    let asked =
        asking(&mut session, "from:ploy invoice OR receipt -lunch is:unread is:flagged", inbox.clone(), &[], None, 25);
    search(&mut session, &asked);
    let asked = asking(&mut session, "after:2026/09/01 before:2026/10/01 ใบแจ้งหนี้", inbox.clone(), &[], None, 25);
    let (parts, _) = search(&mut session, &asked);
    let asked = asking(&mut session, "bcc:tao larger:1K", inbox.clone(), &[], None, 25);
    search(&mut session, &asked);
    let asked = asking(&mut session, "smaller:1M", inbox.clone(), &[], None, 25);
    let (small, _) = search(&mut session, &asked);
    let asked = asking(&mut session, "list:rust-users@lists.example", inbox, &[], None, 25);
    search(&mut session, &asked);

    let searches: Vec<String> = server.take_commands().into_iter().filter(|c| c.starts_with("UID SEARCH")).collect();
    let anywhere = |word: &str| {
        let look_in = |place: &str| format!("{place} \"{word}\"");
        let [subject, from, to, cc, bcc, body] = ["SUBJECT", "FROM", "TO", "CC", "BCC", "BODY"].map(look_in);
        format!("OR {subject} OR {from} OR {to} OR {cc} OR {bcc} {body}")
    };
    let (invoice, receipt, lunch) = (anywhere("invoice"), anywhere("receipt"), anywhere("lunch"));
    let asked = format!("UID SEARCH FROM \"ploy\" OR {invoice} {receipt} NOT {lunch} UNSEEN FLAGGED UNDELETED");
    assert_eq!(searches[0], asked);
    let thai = anywhere("ใบแจ้งหนี้");
    assert_eq!(searches[1], format!("UID SEARCH CHARSET UTF-8 {thai} SINCE 31-Aug-2026 BEFORE 2-Oct-2026 UNDELETED"));
    assert_eq!(listed(&parts[0]), ["ใบแจ้งหนี้"], "found as written");
    assert_eq!(searches[2], "UID SEARCH BCC \"tao\" LARGER 1024 UNDELETED");
    assert_eq!(searches[3], "UID SEARCH SMALLER 1048576 UNDELETED");
    assert_eq!(listed(&small[0]), ["ใบแจ้งหนี้"], "weighed by the server");
    assert_eq!(
        searches[4], "UID SEARCH HEADER LIST-ID \"rust-users.lists.example\" UNDELETED",
        "as the header writes it"
    );
}

#[test]
fn a_word_is_looked_for_where_the_store_looks_and_nowhere_else_in_the_header() {
    let server = TestServer::new();
    let sent_by =
        "Received: from mail.google.example by mx\r\nDKIM-Signature: v=1; b=x9SCBq\r\nCc: Ann <ann@example.com>\r\n";
    server.deliver("INBOX", &format!("{sent_by}{}", mail("Lunch", "Noodles?")), &[]);
    server.deliver("INBOX", &mail("Your statement", "From SCB, for September."), &[]);
    let mut session = server.session();
    let mut found = |input: &str| -> Vec<String> {
        let asked = asking(&mut session, input, SearchArea::AllMail, &[], None, 25);
        search(&mut session, &asked).0.iter().flat_map(listed).collect()
    };
    assert_eq!(found("scb"), ["Your statement"]);
    assert_eq!(found("-scb"), ["Lunch"]);
    assert_eq!(found("google"), [""; 0]);
    assert_eq!(found("to:ann"), ["Lunch"], "whoever a message went to");
}

/// The server's days are those of UTC, which it doesn't say.
#[test]
fn mail_of_the_day_asked_for_is_found_whatever_day_the_server_calls_it() {
    for (hours, came, asked) in
        [(7, "2026-08-31T17:30:00Z", "after:2026/09/01"), (-8, "2026-09-01T02:00:00Z", "before:2026/09/01")]
    {
        let server = TestServer::new();
        server.deliver_at("INBOX", &mail("Close to midnight", "Hello."), came.parse().unwrap());
        let mut session = server.session();
        let mut asked = asking(&mut session, asked, SearchArea::AllMail, &[], None, 25);
        asked.tz = TimeZone::fixed(jiff::tz::offset(hours));
        let (parts, _) = search(&mut session, &asked);
        assert_eq!(parts.iter().flat_map(listed).collect::<Vec<_>>(), ["Close to midnight"], "{hours} from UTC");
    }
}

#[test]
fn a_search_for_a_files_name_or_something_else_is_refused_before_any_connection() {
    let server = TestServer::new();
    let mut session = server.session();
    let asked = asking(&mut session, "filename:report OR invoice", SearchArea::AllMail, &[], None, 25);
    let connections = server.connections();
    let refused = session.search(&asked, &mut |_| {});
    assert!(matches!(refused, Err(ServerError::Refused(_))), "{refused:?}");
    assert_eq!(server.connections(), connections);
}

#[test]
fn a_mailbox_the_server_wont_search_is_passed_over_unless_it_wont_search_any() {
    let server = TestServer::new();
    server.deliver("INBOX", &mail("Invoice 1", "Please pay."), &[]);
    let mut session = server.session();
    let gone = || SearchArea::Mailboxes(vec![mailbox("Gone"), mailbox("INBOX")]);
    let mut asked = asking(&mut session, "invoice", gone(), &[], None, 25);
    asked.mailboxes.push(ore_core::RemoteMailbox::new(mailbox("Gone"), ore_core::MailboxRole::Custom, "Gone"));

    let (parts, _) = search(&mut session, &asked);
    assert_eq!(parts.len(), 1);
    asked.area = SearchArea::Mailboxes(vec![mailbox("Gone")]);
    assert!(matches!(session.search(&asked, &mut |_| {}), Err(ServerError::Refused(_))));
}

#[test]
fn a_page_from_where_no_session_of_this_kind_stopped_is_garbled() {
    let server = TestServer::new();
    let mut session = server.session();
    let asked = asking(&mut session, "invoice", SearchArea::AllMail, &[], Some(SearchToken::new("page 2")), 25);
    assert!(matches!(session.search(&asked, &mut |_| {}), Err(ServerError::Garbled(_))));
}
