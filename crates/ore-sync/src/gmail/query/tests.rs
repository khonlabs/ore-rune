use ore_core::search::{DateBound, Field, Term};
use ore_core::{SearchQuery, TimeZone, Timestamp};

use super::{message_ids, quoted, words};

fn at(second: i64) -> Timestamp {
    Timestamp::from_second(second).unwrap()
}

#[test]
fn a_query_is_said_in_gmails_search_words() {
    let query = SearchQuery {
        clauses: vec![
            vec![Term { negated: false, phrase: false, ..Term::new("ploy@example.com", Field::From) }],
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
    assert_eq!(
        words(&query, at(0), &bangkok),
        "from:ploy@example.com {invoice receipt} subject:\"lunch plans\" -spam filename:report.pdf \
         after:1796058000 is:unread -is:starred has:attachment"
    );
}

#[test]
fn mail_is_searched_for_by_message_ids_of_any_shape() {
    let search = |ids: &[&str]| message_ids(&ids.iter().map(|id| (*id).to_owned()).collect::<Vec<_>>());
    assert_eq!(search(&["a-1$x=y@example.com"]).unwrap(), "{rfc822msgid:a-1$x=y@example.com}");
    assert_eq!(
        search(&["{0F3A}@x", "\"a b\"@x", "a b@x"]).unwrap(),
        "{rfc822msgid:\"{0F3A}@x\" rfc822msgid:\"a b@x\"}",
        "Gmail has no way to search for a quote mark"
    );
    assert_eq!(search(&["\"a\"@x"]), None);
}

#[test]
fn a_value_gmail_would_read_otherwise_is_quoted() {
    assert_eq!(quoted("o'brien", false), "o'brien");
    assert_eq!(quoted("OR", false), "\"OR\"");
    assert_eq!(quoted("{x}", false), "\"{x}\"");
    assert_eq!(quoted("say \"hi\"", true), "\"say  hi\"");
    assert_eq!(quoted("-minus", false), "\"-minus\"");
}

#[test]
fn sizes_go_in_bytes() {
    let query = SearchQuery::parse("larger:5M smaller:6M");
    assert_eq!(words(&query, at(0), &TimeZone::UTC), "larger:5242880 smaller:6291456");
}

#[test]
fn categories_importance_and_mailing_lists_go_in_gmails_words() {
    let said = |input: &str| words(&SearchQuery::parse(input), at(0), &TimeZone::UTC);
    assert_eq!(said("category:promotions"), "{category:promotions}");
    assert_eq!(said("category:social OR category:updates"), "{category:social category:updates}");
    assert_eq!(
        said("category:primary"),
        "-category:promotions -category:social -category:updates -category:forums",
        "what no other category takes, as Ore reads Gmail's labels"
    );
    assert_eq!(said("-category:promotions"), "-category:promotions");
    assert_eq!(said("is:important"), "is:important");
    assert_eq!(said("-is:important"), "-is:important");
    assert_eq!(said("list:rust@lists.example -list:news"), "list:rust@lists.example -list:news");
}
