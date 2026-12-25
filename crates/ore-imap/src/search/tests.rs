use jiff::civil::date;

use super::SearchKey::{self, *};
use crate::testing::{client, sent};

fn text(words: &str) -> Box<SearchKey> {
    Box::new(Body(words.to_owned()))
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
        "a1 UID SEARCH OR BODY \"invoice\" NOT FROM \"ploy@example.com\" SUBJECT \"say \\\"hi\\\"\" \
         SINCE 1-Feb-2026 BEFORE 31-Dec-2026 UNSEEN FLAGGED\r\n"
    );
    assert_eq!(found.uids, [3, 8]);
}

#[test]
fn any_of_many_keys_nest_no_deeper_than_they_have_to() {
    let keys = |count: usize| (1..=count).map(|n| Body(n.to_string())).collect::<Vec<_>>();
    let written = |key: SearchKey| {
        let mut client = client("", "* SEARCH\r\na1 OK\r\n");
        client.uid_search_keys(&[key]).unwrap();
        sent(&client).replace("a1 UID SEARCH ", "").replace("BODY ", "").replace(['"', '\r', '\n'], "")
    };
    assert_eq!(SearchKey::any(keys(0)), None);
    assert_eq!(written(SearchKey::any(keys(1)).unwrap()), "1");
    assert_eq!(written(SearchKey::any(keys(5)).unwrap()), "OR OR OR 1 2 OR 3 4 5");
}

#[test]
fn words_beyond_ascii_go_in_utf8_as_literals() {
    let mut client = client("LITERAL+", "* SEARCH 5\r\na1 OK\r\n");
    client.uid_search_keys(&[Body("ใบแจ้งหนี้".to_owned()), Seen]).unwrap();
    let thai = "ใบแจ้งหนี้";
    assert_eq!(sent(&client), format!("a1 UID SEARCH CHARSET UTF-8 BODY {{{}+}}\r\n{thai} SEEN\r\n", thai.len()));
}

#[test]
fn a_bound_past_any_mail_is_one_a_server_reads() {
    let mut client = client("", "* SEARCH\r\na1 OK\r\n");
    let keys = [Larger(u64::MAX), Smaller(1 << 31), Since(date(1, 1, 1)), Before(date(9999, 12, 31))];
    client.uid_search_keys(&keys).unwrap();
    assert_eq!(
        sent(&client),
        "a1 UID SEARCH LARGER 2147483647 SMALLER 2147483647 SINCE 1-Jan-1900 BEFORE 31-Dec-9999\r\n"
    );
}

#[test]
fn no_keys_find_every_message() {
    let mut client = client("", "* SEARCH\r\na1 OK\r\n");
    let found = client.uid_search_keys(&[]).unwrap();
    assert_eq!(sent(&client), "a1 UID SEARCH ALL\r\n");
    assert!(found.uids.is_empty());
}

#[test]
fn a_header_field_is_named_as_it_is_and_searched_for_text_within_it() {
    let mut quoted = client("", "* SEARCH 4\r\na1 OK\r\n");
    let id = || "root@example.com".to_owned();
    let keys = [Or(Box::new(Header("Message-ID", id())), Box::new(Header("References", id())))];
    let found = quoted.uid_search_keys(&keys).unwrap();
    assert_eq!(
        sent(&quoted),
        "a1 UID SEARCH OR HEADER Message-ID \"root@example.com\" HEADER References \"root@example.com\"\r\n"
    );
    assert_eq!(found.uids, [4]);

    // What a header holds comes from anyone's mail: it goes as a string, never as Ore's own words.
    let mut literal = client("LITERAL+", "a1 OK\r\n");
    literal.uid_search_keys(&[Header("Message-ID", "<a\r\n\" ALL>".to_owned())]).unwrap();
    assert_eq!(sent(&literal), "a1 UID SEARCH HEADER Message-ID {10+}\r\n<a\r\n\" ALL>\r\n");
}

#[test]
fn gmail_is_searched_by_its_own_query_and_ids() {
    let mut gmail =
        client("LITERAL+", "* SEARCH 7\r\na1 OK\r\n* SEARCH 7 9\r\na2 OK\r\n* SEARCH 9\r\na3 OK\r\na4 OK\r\n");
    gmail.uid_search_keys(&[GmailRaw("from:ploy has:attachment".to_owned())]).unwrap();
    gmail.uid_search_keys(&[GmailThread(1_278_455_344_230_334_865)]).unwrap();
    let found = gmail.uid_search_keys(&[GmailMessage(42), Unseen]).unwrap();
    gmail
        .uid_search_keys(&[Or(Box::new(GmailLabel(b"\\Inbox".to_vec())), Box::new(GmailLabel(b"Work".to_vec())))])
        .unwrap();
    assert_eq!(
        sent(&gmail),
        "a1 UID SEARCH X-GM-RAW \"from:ploy has:attachment\"\r\n\
         a2 UID SEARCH X-GM-THRID 1278455344230334865\r\n\
         a3 UID SEARCH X-GM-MSGID 42 UNSEEN\r\n\
         a4 UID SEARCH OR X-GM-LABELS \\Inbox X-GM-LABELS \"Work\"\r\n"
    );
    assert_eq!(found.uids, [9]);

    let mut thai = client("LITERAL+", "a1 OK\r\n");
    thai.uid_search_keys(&[GmailRaw("ใบแจ้งหนี้".to_owned())]).unwrap();
    let words = "ใบแจ้งหนี้";
    assert_eq!(sent(&thai), format!("a1 UID SEARCH CHARSET UTF-8 X-GM-RAW {{{}+}}\r\n{words}\r\n", words.len()));
}
