use ore_calendar::sync::Searched;
use ore_core::ServerError;
use rune::Runtime;

use super::FOOT;
use crate::Kind;
use crate::search::tests::window;
use crate::tests::{ACCOUNT, Host, click, host, settle, shown, shows, texts};

/// The search for `typed`, its results shown.
fn searching(host: Host, typed: &str) -> Runtime<Host> {
    let mut rt = window(host);
    rt.update(|host, _| host.half.search_for(typed));
    settle(&mut rt);
    rt
}

/// Says how the account's search for `words` went.
fn went(rt: &mut Runtime<Host>, words: &str, searched: Searched) {
    rt.update(|host, _| {
        host.searches.insert(ACCOUNT, (vec![words.to_owned()], searched));
    });
    settle(rt);
}

#[test]
fn the_foot_asks_the_services_for_older_events_and_says_how_it_goes() {
    let mut rt = searching(host(Kind::Week), "standup");
    assert!(shown(&rt, "calendar-search-results") && shown(&rt, FOOT));
    click(&mut rt, "calendar-search-older");
    assert_eq!(rt.state.searches.get(&ACCOUNT), Some(&(vec!["standup".to_owned()], Searched::Searching)));
    assert!(shows(&rt, "Searching nok@ore.example…"), "{:?}", texts(&rt));
    assert!(!shown(&rt, "calendar-search-older"));

    went(&mut rt, "standup", Searched::Done);
    assert!(shows(&rt, "Searched nok@ore.example for older events."), "{:?}", texts(&rt));

    rt.update(|host, _| host.half.search_for("standup daily"));
    settle(&mut rt);
    assert!(shown(&rt, "calendar-search-older"), "other words are asked for anew");
}

#[test]
fn a_service_that_couldnt_be_searched_says_why_and_is_asked_again() {
    let mut rt = searching(host(Kind::Week), "standup");
    click(&mut rt, "calendar-search-older");
    went(&mut rt, "standup", Searched::Failed(ServerError::Unavailable("No connection.".to_owned())));
    assert!(shows(&rt, "Couldn’t reach nok@ore.example to search its older events."), "{:?}", texts(&rt));
    click(&mut rt, "calendar-search-again");
    assert_eq!(rt.state.searches.get(&ACCOUNT).map(|(_, searched)| searched), Some(&Searched::Searching));
}

#[test]
fn a_search_that_finds_nothing_here_offers_the_services_under_its_word() {
    let mut rt = searching(host(Kind::Week), "quokka");
    assert!(shown(&rt, "calendar-search-empty") && shown(&rt, FOOT));
    click(&mut rt, "calendar-search-older");
    assert_eq!(rt.state.searches.get(&ACCOUNT), Some(&(vec!["quokka".to_owned()], Searched::Searching)));
}

#[test]
fn there_is_nothing_to_ask_without_a_service_or_a_word_it_looks_for() {
    let rt = searching(host(Kind::Week), "filename:deck");
    assert!(shown(&rt, "calendar-search-empty"));
    assert!(!shown(&rt, FOOT), "a service's search doesn't look in files");

    let mut alone = host(Kind::Week);
    alone.statuses.clear();
    let rt = searching(alone, "standup");
    assert!(!shown(&rt, FOOT), "no account's calendars are kept in step");
}
