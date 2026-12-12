use ore_core::server_search::{Event, step};
use ore_core::{MessageId, Scope, SearchQuery, SearchToken, ServerError, fixture};
use rune::{Runtime, TextEdit};

use super::{FOOTER, PAUSE, ask_now};
use crate::tests::{Host, has, host, texts, window};
use crate::{end_search, next_due, refresh, rows, search_for, typed};

/// A host whose two accounts are kept in step with their servers, `scope` open.
fn serving(scope: Scope) -> Host {
    let mut host = host(scope);
    host.can_search = true;
    host
}

/// What the field holds once the person typed `input` at `now`.
fn type_in(host: &mut Host, input: &str, now: f64) {
    host.list.field = TextEdit::new(input);
    typed(host, now);
}

/// Moves the host's search of the servers on by `event`, as the app's poll would hear it.
fn hear(host: &mut Host, event: Event) {
    let _asks = step(host.servers.as_mut().expect("a search of the servers"), event);
}

fn more() -> Option<SearchToken> {
    Some(SearchToken::new("more"))
}

fn unreachable() -> ServerError {
    ServerError::Unavailable("The server can’t be reached.".to_owned())
}

#[test]
fn typing_asks_the_servers_once_it_pauses_on_a_query_worth_their_time() {
    let mut host = serving(Scope::AllInboxes);
    type_in(&mut host, "in", 10.0);
    assert_eq!(next_due(&host), None, "too short to be worth a server’s time");
    type_in(&mut host, "inv", 10.2);
    assert_eq!(next_due(&host), Some(10.2 + PAUSE));
    type_in(&mut host, "invo", 10.5);
    assert!(!refresh(&mut host, 10.9), "typing hasn’t paused long enough");
    assert!(host.searched.is_empty());

    assert!(refresh(&mut host, 10.5 + PAUSE));
    let invo = (SearchQuery::parse("invo"), Scope::AllMail);
    assert_eq!(host.searched, [Some(invo.clone())], "where the search looks: All Mail");
    assert_eq!(next_due(&host), None);
    type_in(&mut host, "invo ", 12.0);
    assert_eq!(host.searched, [Some(invo)], "the same query: they were asked");

    type_in(&mut host, "in", 13.0);
    assert_eq!(host.searched.last(), Some(&None), "a search of them for another query stops");
    assert_eq!(next_due(&host), None);
}

#[test]
fn return_asks_at_once_and_again_only_what_failed() {
    let mut host = serving(Scope::AllInboxes);
    search_for(&mut host, "ab");
    assert_eq!(host.searched, [Some((SearchQuery::parse("ab"), Scope::AllMail))], "short, but asked for");
    ask_now(&mut host);
    assert_eq!(host.searched.len(), 1, "asked already, and none failed");
    assert!(host.mores.is_empty());

    hear(&mut host, Event::Failed { account: fixture::WORK, why: unreachable() });
    ask_now(&mut host);
    assert_eq!(host.searched.len(), 1);
    assert_eq!(host.mores, [true], "what failed is asked again");

    end_search(&mut host);
    assert_eq!(host.searched.last(), Some(&None), "no search, no search of the servers");
}

#[test]
fn a_search_where_no_server_is_kept_asks_none() {
    let mut host = host(Scope::AllInboxes);
    search_for(&mut host, "invoice");
    type_in(&mut host, "invoices", 1.0);
    assert!(host.searched.is_empty());
    assert_eq!(next_due(&host), None);
}

#[test]
fn the_servers_hits_join_the_results_held_back_past_how_far_their_pages_reached() {
    let mut host = serving(Scope::AllMail);
    search_for(&mut host, "zzzqqq");
    host.answer_finds();
    assert!(rows(&host).is_empty(), "nothing here says it");

    let all: Vec<MessageId> = host.store.messages_in(Scope::AllMail).into_owned();
    let (newer, older) = (all[0], all[3]);
    let newer_at = host.store.message(newer).unwrap().received;
    hear(&mut host, Event::Found { account: fixture::PERSONAL, hits: vec![newer, older] });
    hear(&mut host, Event::Ended { account: fixture::PERSONAL, next: more(), frontier: Some(newer_at) });
    assert_eq!(rows(&host).rows(), [newer], "older mail waits on the next page, which may have more");
    hear(&mut host, Event::Ended { account: fixture::WORK, next: None, frontier: None });
    assert_eq!(rows(&host).rows(), [newer]);

    hear(&mut host, Event::More { again: false });
    hear(&mut host, Event::Ended { account: fixture::PERSONAL, next: None, frontier: None });
    assert_eq!(rows(&host).rows(), [newer, older], "every page given: nothing held back");
}

#[test]
fn the_end_of_the_results_asks_for_the_next_pages_until_a_server_fails() {
    let mut host = serving(Scope::AllMail);
    search_for(&mut host, "zzzqqq");
    host.answer_finds();
    assert!(!refresh(&mut host, 0.0), "both servers read their first page");

    hear(&mut host, Event::Ended { account: fixture::PERSONAL, next: more(), frontier: None });
    hear(&mut host, Event::Ended { account: fixture::WORK, next: more(), frontier: None });
    assert!(refresh(&mut host, 0.0), "no rows: the end shows");
    assert_eq!(host.mores, [false]);
    assert!(!refresh(&mut host, 0.0), "asked once while they read");

    hear(&mut host, Event::Ended { account: fixture::PERSONAL, next: more(), frontier: None });
    hear(&mut host, Event::Failed { account: fixture::WORK, why: unreachable() });
    assert!(!refresh(&mut host, 0.0), "the person asks again once one failed");
    assert_eq!(host.mores, [false]);
}

// In a window.

fn serving_window(scope: Scope) -> Runtime<Host> {
    let mut rt = window(scope);
    rt.update(|s, _| s.can_search = true);
    rt
}

fn has_text(rt: &Runtime<Host>, text: &str) -> bool {
    texts(rt).iter().any(|t| t == text)
}

#[test]
fn the_footer_names_the_servers_searched_and_says_why_one_couldnt_be() {
    let mut rt = serving_window(Scope::AllInboxes);
    rt.update(|s, _| {
        search_for(s, "lunch");
        s.answer_finds();
    });
    rt.frame(1.0 / 60.0);
    assert!(has(&rt, FOOTER), "under the few results");
    assert!(has_text(&rt, "Searching Personal and Work…"));

    rt.update(|s, _| {
        hear(s, Event::Ended { account: fixture::PERSONAL, next: None, frontier: None });
        hear(s, Event::Failed { account: fixture::WORK, why: ServerError::RateLimited("Slow down.".to_owned()) });
    });
    rt.frame(1.0 / 60.0);
    assert!(has_text(&rt, "Work asked Ore to slow down. Try again in a minute."));
    rt.click("message-search-again");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.mores, [true], "Try Again");
    assert!(has_text(&rt, "Searching Work…"));

    rt.update(|s, _| hear(s, Event::Ended { account: fixture::WORK, next: None, frontier: None }));
    rt.frame(1.0 / 60.0);
    assert!(!has(&rt, FOOTER), "every server gave every hit");
}

#[test]
fn an_empty_search_waits_on_the_servers_and_offers_to_ask_them() {
    let mut rt = serving_window(Scope::AllInboxes);
    rt.update(|s, _| {
        type_in(s, "zq", 0.0);
        s.answer_finds();
    });
    rt.frame(1.0 / 60.0);
    assert!(has_text(&rt, "No Results"));
    rt.click("message-search-on-server");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.searched, [Some((SearchQuery::parse("zq"), Scope::AllMail))]);
    assert!(has_text(&rt, "Searching…"), "in place of No Results while they search");

    rt.update(|s, _| {
        hear(s, Event::Failed { account: fixture::PERSONAL, why: unreachable() });
        hear(s, Event::Ended { account: fixture::WORK, next: None, frontier: None });
    });
    rt.frame(1.0 / 60.0);
    assert!(has_text(&rt, "No Results"));
    assert!(has_text(&rt, "Couldn’t reach Personal. Showing mail on this computer."));
    assert!(has(&rt, "message-search-again"));

    rt.update(|s, _| s.can_search = false);
    rt.update(|s, _| type_in(s, "zqx", 1.0));
    rt.update(|s, _| s.answer_finds());
    rt.frame(1.0 / 60.0);
    assert!(has_text(&rt, "No Results"));
    assert!(!has(&rt, "message-search-on-server"), "no server to search");
}

#[test]
fn a_search_no_account_has_anywhere_to_look_for_says_so() {
    let mut rt = serving_window(Scope::AllInboxes);
    rt.update(|s, _| {
        search_for(s, "zzzqqq");
        s.answer_finds();
        let query = SearchQuery::parse("zzzqqq");
        s.servers = Some(ore_core::server_search::Search::start(9, query, Scope::AllMail, []).0);
    });
    rt.frame(1.0 / 60.0);
    assert!(has_text(&rt, "No account has a mailbox on its server for this search. Showing mail on this computer."));
}
