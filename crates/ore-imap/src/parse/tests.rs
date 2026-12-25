use super::Cursor;
use crate::Error;

/// The start of `written`, which has no literals.
fn line(written: &[u8]) -> Cursor<'_> {
    Cursor::new(written, Vec::new())
}

#[test]
fn atoms_end_at_a_space_a_bracket_or_a_parenthesis() {
    let mut cursor = line(b"FLAGS (\\Seen $Junk) BODY[HEADER]");
    assert_eq!(cursor.atom().unwrap(), "FLAGS");
    cursor.space().unwrap();
    assert_eq!(cursor.flag_list().unwrap(), ["\\Seen", "$Junk"]);
    cursor.space().unwrap();
    assert_eq!(cursor.atom().unwrap(), "BODY");
    assert!(cursor.eat(b'['));
    assert_eq!(cursor.section_to_bracket().unwrap(), "HEADER");
    assert!(cursor.at_end());
}

#[test]
fn an_empty_atom_is_garbled() {
    assert!(matches!(line(b" x").atom(), Err(Error::Garbled(_))));
    assert!(matches!(line(b"").atom(), Err(Error::Garbled(_))));
}

#[test]
fn numbers_are_read_whole_and_checked_for_size() {
    assert_eq!(line(b"917162500 ").number().unwrap(), 917_162_500);
    assert_eq!(line(b"4294967295").number32().unwrap(), u32::MAX);
    assert!(matches!(line(b"4294967296").number32(), Err(Error::Garbled(_))));
    assert!(matches!(line(b"x").number(), Err(Error::Garbled(_))));
}

#[test]
fn quoted_strings_lose_their_escapes() {
    let mut cursor = line(br#""a \"b\" \\c" rest"#);
    assert_eq!(cursor.string().unwrap(), br#"a "b" \c"#);
    assert_eq!(cursor.rest(), " rest");
}

/// As iCloud leaves those of a name or an id it hands on.
#[test]
fn a_quote_left_unescaped_is_part_of_its_string() {
    let mut cursor = line(br#""<"bo b"@x.example>" "Report "final".pdf") rest"#);
    assert_eq!(cursor.string().unwrap(), br#"<"bo b"@x.example>"#);
    cursor.space().unwrap();
    assert_eq!(cursor.string().unwrap(), br#"Report "final".pdf"#);
    assert_eq!(cursor.rest(), ") rest");
    assert_eq!(line(br#""/" INBOX"#).string().unwrap(), b"/", "what follows a space may be a word");
    assert_eq!(line(br#""" x"#).string().unwrap(), b"");
}

#[test]
fn among_strings_no_word_follows_one() {
    let mut cursor = line(br#""The "big" one" "x" NIL"#);
    let strings = cursor.among_strings(|cursor| {
        let first = cursor.string()?;
        cursor.space()?;
        Ok([first, cursor.string()?])
    });
    assert_eq!(strings.unwrap(), [br#"The "big" one"#.to_vec(), b"x".to_vec()]);
    assert_eq!(cursor.rest(), " NIL");
}

#[test]
fn a_quoted_string_ends_on_its_line() {
    assert!(matches!(line(b"\"open\r\n").string(), Err(Error::Garbled(_))));
}

#[test]
fn literals_are_the_bytes_they_announce() {
    let literals = vec![(5, b"ab\r\nc".to_vec()), (12, b"abc".to_vec())];
    let mut cursor = Cursor::new(b"{5}\r\n {3+}\r\n)", literals);
    assert_eq!(cursor.string().unwrap(), b"ab\r\nc");
    cursor.space().unwrap();
    assert_eq!(cursor.string().unwrap(), b"abc");
    assert!(cursor.eat(b')'));
}

#[test]
fn a_literal_that_never_came_is_garbled() {
    assert!(matches!(line(b"{9}\r\nabc").string(), Err(Error::Garbled(_))));
    assert!(matches!(line(b"{18446744073709551616}\r\nabc").string(), Err(Error::Garbled(_))));
}

#[test]
fn nil_is_no_string() {
    assert_eq!(line(b"NIL").nstring().unwrap(), None);
    assert_eq!(line(b"nil").nstring().unwrap(), None);
    assert_eq!(line(b"\"x\"").nstring().unwrap(), Some(b"x".to_vec()));
}

#[test]
fn an_astring_may_be_an_atom_holding_a_bracket() {
    assert_eq!(line(b"[Gmail]/Sent").astring().unwrap(), b"[Gmail]/Sent");
    assert_eq!(line(b"\"[Gmail]/All Mail\"").astring().unwrap(), b"[Gmail]/All Mail");
}

#[test]
fn values_are_passed_over_whole() {
    let written = b"(\"a\" NIL (1 2 {3}\r\n) BODY[HEADER.FIELDS (DATE)]<0>) ENVELOPE (NIL) END";
    let mut cursor = Cursor::new(written, vec![(19, b"x y".to_vec())]);
    cursor.skip_value().unwrap();
    assert_eq!(cursor.rest(), " ENVELOPE (NIL) END");
}

#[test]
fn values_run_together_in_a_list_are_passed_over_whole() {
    let mut cursor = line(b"((NIL \"a\")(NIL \"b\") \"MIXED\" (1)(2)) END");
    cursor.skip_value().unwrap();
    assert_eq!(cursor.rest(), " END");
}

#[test]
fn lists_nested_too_deeply_are_garbled() {
    let deep = format!("{}{}", "(".repeat(40), ")".repeat(40));
    assert!(matches!(line(deep.as_bytes()).skip_value(), Err(Error::Garbled(_))));
}

#[test]
fn the_rest_of_the_line_loses_its_line_end() {
    assert_eq!(line(b"done here\r\n").rest(), "done here");
    assert_eq!(line(b"").rest(), "");
}

#[test]
fn a_garbled_response_says_where() {
    let mut cursor = line(b"* 12 FETCH (UID x)\r\n");
    cursor.eat_word(b"* 12 FETCH (UID ");
    let Err(Error::Garbled(at)) = cursor.number() else { panic!("a number was looked for") };
    assert_eq!(at, "Looked for a number at byte 16 of “* 12 FETCH (UID x)”.");
}
