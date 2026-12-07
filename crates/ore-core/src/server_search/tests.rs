use jiff::Timestamp;

use super::*;

const HOME: AccountId = AccountId(1);
const WORK: AccountId = AccountId(2);

fn query() -> SearchQuery {
    SearchQuery::parse("invoice")
}

fn at(seconds: i64) -> Option<Timestamp> {
    Some(Timestamp::from_second(1_796_428_800 + seconds).unwrap())
}

fn token(at: &str) -> SearchToken {
    SearchToken::new(at)
}

fn started() -> Search {
    let (search, asks) = Search::start(7, query(), Scope::AllMail, [HOME, WORK]);
    assert_eq!(asks, vec![Ask { account: HOME, after: None }, Ask { account: WORK, after: None }]);
    search
}

fn ended(search: &mut Search, account: AccountId, next: Option<&str>, frontier: Option<Timestamp>) {
    let asks = step(search, Event::Ended { account, next: next.map(token), frontier });
    assert!(asks.is_empty());
}

#[test]
fn a_search_asks_each_account_it_reaches_for_its_first_page_and_holds_nothing_back_meanwhile() {
    let search = started();
    assert_eq!(search.number(), 7);
    assert!(search.is_for(&query(), Scope::AllMail));
    assert!(!search.is_for(&query(), Scope::AllInboxes), "from elsewhere it is another search");
    assert_eq!(search.reading().collect::<Vec<_>>(), vec![HOME, WORK]);
    assert_eq!(search.accounts().collect::<Vec<_>>(), vec![HOME, WORK]);
    assert_eq!(search.frontier(), None);
    assert!(!search.has_more());
    assert!(!search.reaches_none());
}

#[test]
fn hits_come_in_the_order_found_each_once() {
    let mut search = started();
    step(&mut search, Event::Found { account: HOME, hits: vec![MessageId(3), MessageId(1)] });
    step(&mut search, Event::Found { account: WORK, hits: vec![MessageId(1), MessageId(9)] });
    assert_eq!(search.hits(), &[MessageId(3), MessageId(1), MessageId(9)]);
    assert_eq!(search.server_hits(), ServerHits { hits: &[MessageId(3), MessageId(1), MessageId(9)], frontier: None });
}

#[test]
fn a_page_with_more_holds_back_mail_older_than_how_far_it_reached_and_the_newest_frontier_counts() {
    let mut search = started();
    ended(&mut search, HOME, Some("home-2"), at(100));
    assert_eq!(search.part(HOME), Some(&Part::More { next: token("home-2"), frontier: at(100) }));
    assert_eq!(search.frontier(), at(100));
    assert!(search.has_more());
    ended(&mut search, WORK, Some("work-2"), at(300));
    assert_eq!(search.frontier(), at(300), "WORK may have hits newer than HOME's frontier yet");
    assert_eq!(search.reading().count(), 0);
}

#[test]
fn a_server_that_gave_every_hit_holds_nothing_back() {
    let mut search = started();
    ended(&mut search, HOME, None, None);
    ended(&mut search, WORK, Some("work-2"), at(300));
    assert_eq!(search.part(HOME), Some(&Part::Done));
    assert_eq!(search.frontier(), at(300));
    ended(&mut search, WORK, None, None);
    assert_eq!(search.part(WORK), Some(&Part::More { next: token("work-2"), frontier: at(300) }), "none was asked");

    step(&mut search, Event::More { again: false });
    ended(&mut search, WORK, None, None);
    assert_eq!(search.part(WORK), Some(&Part::Done));
    assert_eq!(search.frontier(), None);
    assert!(!search.has_more());
}

#[test]
fn more_asks_each_server_with_more_for_its_next_page_holding_its_frontier_meanwhile() {
    let mut search = started();
    ended(&mut search, HOME, Some("home-2"), at(100));
    ended(&mut search, WORK, None, None);

    let asks = step(&mut search, Event::More { again: false });
    assert_eq!(asks, vec![Ask { account: HOME, after: Some(token("home-2")) }]);
    assert_eq!(search.part(HOME), Some(&Part::Reading { after: Some(token("home-2")), frontier: at(100) }));
    assert_eq!(search.frontier(), at(100), "letting go meanwhile would show rows the page may hide again");
    assert!(step(&mut search, Event::More { again: false }).is_empty(), "a page asked for is asked once");
}

#[test]
fn a_page_that_failed_says_why_and_is_asked_again_only_when_the_person_asks_again() {
    let mut search = started();
    ended(&mut search, HOME, Some("home-2"), at(100));
    step(&mut search, Event::More { again: false });
    let why = ServerError::Unavailable("No connection.".to_owned());
    step(&mut search, Event::Failed { account: HOME, why: why.clone() });
    step(&mut search, Event::Failed { account: WORK, why: why.clone() });

    assert_eq!(search.failures().collect::<Vec<_>>(), vec![(HOME, &why), (WORK, &why)]);
    assert_eq!(search.frontier(), None, "a server that failed holds nothing back");
    assert!(step(&mut search, Event::More { again: false }).is_empty());

    let asks = step(&mut search, Event::More { again: true });
    assert_eq!(
        asks,
        vec![Ask { account: HOME, after: Some(token("home-2")) }, Ask { account: WORK, after: None }],
        "each from the page that failed"
    );
    assert_eq!(search.frontier(), at(100));
    assert_eq!(search.failures().count(), 0);
}

#[test]
fn an_account_gone_takes_its_part_and_its_late_hits_are_passed_over() {
    let mut search = started();
    step(&mut search, Event::Gone(WORK));
    step(&mut search, Event::Found { account: WORK, hits: vec![MessageId(4)] });
    assert_eq!(search.reading().collect::<Vec<_>>(), vec![HOME]);
    assert_eq!(search.accounts().collect::<Vec<_>>(), vec![HOME]);
    assert!(search.hits().is_empty());
}

#[test]
fn a_search_no_server_can_take_reaches_none() {
    let (search, asks) = Search::start(1, query(), Scope::AllMail, []);
    assert!(asks.is_empty());
    assert!(search.reaches_none());
    assert_eq!(search.reading().count(), 0);
}
