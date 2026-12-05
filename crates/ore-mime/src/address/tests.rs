use super::*;

fn emails(addresses: &[Address]) -> Vec<&str> {
    addresses.iter().map(|a| a.email.as_str()).collect()
}

#[test]
fn reads_address_lists() {
    let list = parse_list(r#""Doe, Jane" <jane@x.com>, bob@y.com (Bob), =?UTF-8?B?4Lib4Lil4Lit4Lii?= <ploy@z.com>"#);
    assert_eq!(
        list,
        [Address::new("Doe, Jane", "jane@x.com"), Address::new("Bob", "bob@y.com"), Address::new("ปลอย", "ploy@z.com")]
    );
    assert_eq!(
        parse_list("'Mika' <mika@x.com>; <nok@x.com>"),
        [Address::new("Mika", "mika@x.com"), Address::email("nok@x.com")]
    );
    assert!(parse_list("").is_empty());
}

#[test]
fn reads_groups() {
    assert_eq!(emails(&parse_list("Team: a@b.com, c@d.com;")), ["a@b.com", "c@d.com"]);
    assert!(parse_list("undisclosed-recipients:;").is_empty());
}

#[test]
fn a_decoded_line_break_never_reaches_a_name() {
    // "x\r\nBcc: spy@evil.com\r\n\r\n" as a Q-encoded display name.
    let parsed = parse_list("=?UTF-8?Q?x=0D=0ABcc=3A_spy=40evil.com=0D=0A=0D=0A?= <a@b.com>");
    assert_eq!(parsed.len(), 1);
    assert!(!parsed[0].name.contains(['\r', '\n']));
}

#[test]
fn a_typed_field_keeps_what_is_not_an_address() {
    assert_eq!(
        parse_typed("alice@x.com, bob ,  , Carol <carol@y.com>; dave@"),
        [
            Typed::Address(Address::email("alice@x.com")),
            Typed::Unreadable("bob".to_owned()),
            Typed::Address(Address::new("Carol", "carol@y.com")),
            // It has its "@": an address, which the composer then finds no server would take.
            Typed::Address(Address::email("dave@")),
        ]
    );
    // A name alone in brackets is no address either; an empty group names no one and isn't a mistake.
    assert_eq!(parse_typed("Bob <bob>"), [Typed::Unreadable("Bob <bob>".to_owned())]);
    assert!(parse_typed("undisclosed-recipients:;").is_empty());
    assert_eq!(parse_typed("Team: bob"), [Typed::Unreadable("Team: bob".to_owned())]);
    assert!(parse_typed("").is_empty());
}

#[test]
fn names_round_trip_through_format_and_parse() {
    for address in [
        Address::new(r#"Ploy "P" \ Co., Ltd"#, "ploy@x.com"),
        Address::new("พลอย ใจดี", "ploy@x.com"),
        Address::new("Looks =?UTF-8?B?4LiB?= encoded", "a@x.com"),
        Address::new("N".repeat(1_000), "me@x.com"),
        Address::email("plain@x.com"),
    ] {
        let formatted = format(&address);
        assert!(formatted.is_ascii(), "{formatted}");
        assert_eq!(parse_list(&formatted.replace("\r\n", "")), [address]);
    }
    assert_eq!(format(&Address::new("Ploy", "ploy@x.com")), "Ploy <ploy@x.com>");
    assert_eq!(format(&Address::new("x\r\nBcc: spy@evil.com", "a@b.com\r\n")), "\"x  Bcc: spy@evil.com\" <a@b.com>");
}

#[test]
fn display_format_shows_names_as_they_read() {
    let thai = Address::new("พลอย ใจดี", "ploy@x.com");
    assert_eq!(display_format(&thai), "พลอย ใจดี <ploy@x.com>");
    assert_eq!(parse_list(&display_format(&thai)), [thai]);
    let quoted = Address::new(r#"ใจดี, "P" \ Co."#, "ploy@x.com");
    assert!(!display_format(&quoted).contains("=?"));
    assert_eq!(parse_list(&display_format(&quoted)), [quoted]);
    assert!(!display_format(&Address::new("x\r\nBcc: spy@evil.com", "a@b.com")).contains('\n'));
    assert_eq!(display_format(&Address::email("a@b.com")), "a@b.com");
}

#[test]
fn reads_message_ids() {
    assert_eq!(message_ids("<a@b> <c@d>"), ["a@b", "c@d"]);
    assert_eq!(message_ids(" bare-id@x "), ["bare-id@x"]);
    assert!(message_ids("").is_empty());
    assert!(message_ids("<unclosed@x").is_empty());
}

#[test]
fn drops_ids_longer_than_a_header_line() {
    let overlong = "x".repeat(MAX_MESSAGE_ID_LEN + 1);
    assert_eq!(message_ids(&format!("<a@b> <{overlong}> <c@d>")), ["a@b", "c@d"]);
    assert!(message_ids(&overlong).is_empty());
    // Brackets that never close, folded with a tab so no space stops the bare-id fallback.
    let unclosed = format!("{}\t{}", "<".repeat(50_000), "<".repeat(50_000));
    assert!(message_ids(&unclosed).is_empty());
}

#[test]
fn references_keep_the_root_and_the_newest() {
    let ids: Vec<String> = (1..=100).map(|n| format!("{n}@x")).collect();
    let kept = trim_references(ids);
    assert_eq!(kept.len(), MAX_REFERENCES);
    assert_eq!(kept[0], "1@x");
    assert_eq!(kept[1], format!("{}@x", 100 - MAX_REFERENCES + 2));
    assert_eq!(kept.last().map(String::as_str), Some("100@x"));
    let short = vec!["a".to_owned(), "b".to_owned()];
    assert_eq!(trim_references(short.clone()), short);
}
