use jiff::civil::date;

use super::SearchKey::{self, *};
use crate::testing::{client, sent};

fn text(words: &str) -> Box<SearchKey> {
    Box::new(Text(words.to_owned()))
}

#[test]
fn keys_side_by_side_must_all_match_and_words_go_as_strings() {
    let mut client = client("", "* SEARCH 3 8\r\na1 OK\r\n");
    let keys = [
        Or(text("invoice"), Box::new(Not(Box::new(From("ploy@example.com".to_owned()))))),
        Subject("say \"hi\"".to_owned()),
        Since(date(2026, 2, 1)),
        Before(date(2026, 12, 31)),
        Unseen,
        Flagged,
    ];
    let found = client.uid_search_keys(&keys).unwrap();
    assert_eq!(
        sent(&client),
        "a1 UID SEARCH OR TEXT \"invoice\" NOT FROM \"ploy@example.com\" SUBJECT \"say \\\"hi\\\"\" \
         SINCE 1-Feb-2026 BEFORE 31-Dec-2026 UNSEEN FLAGGED\r\n"
    );
    assert_eq!(found.uids, [3, 8]);
}

#[test]
fn words_beyond_ascii_go_in_utf8_as_literals() {
    let mut client = client("LITERAL+", "* SEARCH 5\r\na1 OK\r\n");
    client.uid_search_keys(&[Text("ใบแจ้งหนี้".to_owned()), Seen]).unwrap();
    let thai = "ใบแจ้งหนี้";
    assert_eq!(sent(&client), format!("a1 UID SEARCH CHARSET UTF-8 TEXT {{{}+}}\r\n{thai} SEEN\r\n", thai.len()));
}

#[test]
fn no_keys_find_every_message() {
    let mut client = client("", "* SEARCH\r\na1 OK\r\n");
    let found = client.uid_search_keys(&[]).unwrap();
    assert_eq!(sent(&client), "a1 UID SEARCH ALL\r\n");
    assert!(found.uids.is_empty());
}
