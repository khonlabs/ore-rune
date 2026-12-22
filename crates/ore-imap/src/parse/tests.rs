use super::Cursor;
use crate::Error;

#[test]
fn atoms_end_at_a_space_a_bracket_or_a_parenthesis() {
    let mut cursor = Cursor::new(b"FLAGS (\\Seen $Junk) BODY[HEADER]");
    assert_eq!(cursor.atom().unwrap(), "FLAGS");
    cursor.space().unwrap();
    assert_eq!(cursor.atom_list().unwrap(), ["\\Seen", "$Junk"]);
    cursor.space().unwrap();
    assert_eq!(cursor.atom().unwrap(), "BODY");
    assert!(cursor.eat(b'['));
    assert_eq!(cursor.section_to_bracket().unwrap(), "HEADER");
    assert!(cursor.at_end());
}

#[test]
fn an_empty_atom_is_garbled() {
    assert!(matches!(Cursor::new(b" x").atom(), Err(Error::Garbled(_))));
    assert!(matches!(Cursor::new(b"").atom(), Err(Error::Garbled(_))));
}

#[test]
fn numbers_are_read_whole_and_checked_for_size() {
    assert_eq!(Cursor::new(b"917162500 ").number().unwrap(), 917_162_500);
    assert_eq!(Cursor::new(b"4294967295").number32().unwrap(), u32::MAX);
    assert!(matches!(Cursor::new(b"4294967296").number32(), Err(Error::Garbled(_))));
    assert!(matches!(Cursor::new(b"x").number(), Err(Error::Garbled(_))));
}

#[test]
fn quoted_strings_lose_their_escapes() {
    let mut cursor = Cursor::new(br#""a \"b\" \\c" rest"#);
    assert_eq!(cursor.string().unwrap(), br#"a "b" \c"#);
    assert_eq!(cursor.rest(), " rest");
}

#[test]
fn a_quoted_string_ends_on_its_line() {
    assert!(matches!(Cursor::new(b"\"open\r\n").string(), Err(Error::Garbled(_))));
}

#[test]
fn literals_are_the_bytes_they_announce() {
    let mut cursor = Cursor::new(b"{5}\r\nab\r\nc)");
    assert_eq!(cursor.string().unwrap(), b"ab\r\nc");
    assert!(cursor.eat(b')'));
    let mut cursor = Cursor::new(b"{3+}\r\nabc");
    assert_eq!(cursor.literal().unwrap(), b"abc");
}

#[test]
fn a_literal_longer_than_the_response_is_garbled() {
    assert!(matches!(Cursor::new(b"{9}\r\nabc").literal(), Err(Error::Garbled(_))));
    assert!(matches!(Cursor::new(b"{18446744073709551615}\r\nabc").literal(), Err(Error::Garbled(_))));
}

#[test]
fn nil_is_no_string() {
    assert_eq!(Cursor::new(b"NIL").nstring().unwrap(), None);
    assert_eq!(Cursor::new(b"nil").nstring().unwrap(), None);
    assert_eq!(Cursor::new(b"\"x\"").nstring().unwrap(), Some(b"x".to_vec()));
}

#[test]
fn an_astring_may_be_an_atom_holding_a_bracket() {
    assert_eq!(Cursor::new(b"[Gmail]/Sent").astring().unwrap(), b"[Gmail]/Sent");
    assert_eq!(Cursor::new(b"\"[Gmail]/All Mail\"").astring().unwrap(), b"[Gmail]/All Mail");
}

#[test]
fn values_are_passed_over_whole() {
    let mut cursor = Cursor::new(b"(\"a\" NIL (1 2 {3}\r\nx y) BODY[HEADER.FIELDS (DATE)]<0>) ENVELOPE (NIL) END");
    cursor.skip_value().unwrap();
    assert_eq!(cursor.rest(), " ENVELOPE (NIL) END");
}

#[test]
fn values_run_together_in_a_list_are_passed_over_whole() {
    let mut cursor = Cursor::new(b"((NIL \"a\")(NIL \"b\") \"MIXED\" (1)(2)) END");
    cursor.skip_value().unwrap();
    assert_eq!(cursor.rest(), " END");
}

#[test]
fn lists_nested_too_deeply_are_garbled() {
    let deep = format!("{}{}", "(".repeat(40), ")".repeat(40));
    assert!(matches!(Cursor::new(deep.as_bytes()).skip_value(), Err(Error::Garbled(_))));
}

#[test]
fn the_rest_of_the_line_loses_its_line_end() {
    assert_eq!(Cursor::new(b"done here\r\n").rest(), "done here");
    assert_eq!(Cursor::new(b"").rest(), "");
}

#[test]
fn a_garbled_response_says_where() {
    let mut cursor = Cursor::new(b"* 12 FETCH (UID x)\r\n");
    cursor.eat_word(b"* 12 FETCH (UID ");
    let Err(Error::Garbled(at)) = cursor.number() else { panic!("a number was looked for") };
    assert_eq!(at, "Looked for a number at byte 16 of “* 12 FETCH (UID x)”.");
}
