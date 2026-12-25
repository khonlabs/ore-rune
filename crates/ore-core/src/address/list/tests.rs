use super::*;

fn addresses(raw: &str) -> Vec<Address> {
    parse_typed(raw).into_iter().filter_map(Typed::address).collect()
}

#[test]
fn reads_address_lists() {
    assert_eq!(
        addresses(r#""Doe, Jane" <jane@x.com>, bob@y.com (Bob)"#),
        [Address::new("Doe, Jane", "jane@x.com"), Address::new("Bob", "bob@y.com")]
    );
    assert_eq!(
        addresses("'Mika' <mika@x.com>; <nok@x.com>"),
        [Address::new("Mika", "mika@x.com"), Address::email("nok@x.com")]
    );
    assert_eq!(addresses(r#""Ploy \"P\" \\ Co." <p@x.com>"#), [Address::new(r#"Ploy "P" \ Co."#, "p@x.com")]);
    assert!(parse_typed("").is_empty());
}

#[test]
fn reads_groups() {
    let emails: Vec<String> = addresses("Team: a@b.com, c@d.com;").into_iter().map(|a| a.email).collect();
    assert_eq!(emails, ["a@b.com", "c@d.com"]);
    assert!(parse_typed("undisclosed-recipients:;").is_empty());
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
    assert_eq!(parse_typed("Team: bob"), [Typed::Unreadable("Team: bob".to_owned())]);
}

#[test]
fn a_line_break_never_reaches_a_name() {
    let parsed = addresses("\"x\r\nBcc: spy@evil.com\" <a@b.com>");
    assert_eq!(parsed, [Address::new("x  Bcc: spy@evil.com", "a@b.com")]);
}

#[test]
fn what_an_address_is_written_as_reads_back_the_same() {
    for address in [
        Address::new("พลอย ใจดี", "ploy@x.com"),
        Address::new(r#"ใจดี, "P" \ Co."#, "ploy@x.com"),
        Address::email("plain@x.com"),
    ] {
        assert_eq!(addresses(&address.to_string()), [address]);
    }
}

#[test]
fn an_entry_naming_more_than_one_mailbox_is_unreadable() {
    // Reading one address out of it would leave whoever else it names out, unseen.
    for typed in [
        "Jane <jane@x.com> bob@y.com",
        "Jane <jane@x.com> \"bob@y.com\"",
        "<a@x.com> <b@x.com>",
        "Ploy <a@x.com> Nok <b@x.com>",
        "<a@x.com>>",
        "Jane <jane@x.com",
    ] {
        assert_eq!(parse_typed(typed), [Typed::Unreadable(typed.to_owned())], "{typed}");
    }
}

#[test]
fn brackets_in_a_quoted_name_or_a_comment_are_no_second_address() {
    assert_eq!(addresses(r#""Ploy <Work>" <ploy@x.com>"#), [Address::new("Ploy <Work>", "ploy@x.com")]);
    assert_eq!(addresses("Ploy (at <work>) <ploy@x.com> (Work)"), [Address::new("Ploy (at <work>)", "ploy@x.com")]);
    // A quote that never closes quotes nothing, as mail in the wild leaves it.
    assert_eq!(addresses(r#""Ploy <ploy@x.com>"#), [Address::new("\"Ploy", "ploy@x.com")]);
}

/// RFC 5322 appendix A.5 and A.6.3: comments and spaces stand anywhere between the words of an address.
#[test]
fn an_address_reads_whatever_stands_between_its_words() {
    let pete = [Address::new("Pete(A nice \\) chap)", "pete@silly.test")];
    assert_eq!(addresses(r"Pete(A nice \) chap) <pete(his account)@silly.test(his host)>"), pete);
    assert_eq!(addresses("<very.long.name\r\n @example.com>"), [Address::email("very.long.name@example.com")]);
    assert_eq!(addresses("john . doe @ example . com (John)")[0].name, "John");
    assert_eq!(addresses("(John) john(x)@example.com"), [Address::new("John", "john@example.com")]);
    assert_eq!(addresses(r#""a(b)c"@example.com"#), [Address::email(r#""a(b)c"@example.com"#)]);
    assert_eq!(addresses("<jane doe@x.com>"), [Address::email("jane doe@x.com")], "no address, and not made one");
}

/// Read as holding what follows it, any of these would leave out everyone named after it.
#[test]
fn a_quote_a_comment_or_a_bracket_that_never_closes_holds_no_one() {
    let bob = Address::new("Bob", "bob@y.com");
    for (unclosed, name) in
        [("\"Jane", "\"Jane"), ("Jane (Work", "Jane (Work"), ("Jane =(", "Jane =("), ("O\"Neil (", "O\"Neil (")]
    {
        let raw = format!("{unclosed} <jane@x.com>, Bob <bob@y.com>; nok@z.com");
        assert_eq!(
            addresses(&raw),
            [Address::new(name, "jane@x.com"), bob.clone(), Address::email("nok@z.com")],
            "{raw}"
        );
    }
    let raw = "Jane <jane@x.com, Bob <bob@y.com>, Nok (B) <nok@z.com>";
    let unreadable = Typed::Unreadable("Jane <jane@x.com".to_owned());
    let rest = [bob.clone(), Address::new("Nok (B)", "nok@z.com")].map(Typed::Address);
    assert_eq!(parse_typed(raw), [&[unreadable][..], &rest].concat());
    // Those that close hold their commas and colons still.
    assert_eq!(addresses("Bob (Work, home: both) <bob@y.com>"), [Address::new("Bob (Work, home: both)", "bob@y.com")]);
    assert_eq!(addresses("<@a.com,@b.com:bob@y.com>").len(), 1);
}

#[test]
fn an_address_is_read_without_what_it_was_copied_with() {
    for copied in [
        "'bob@x.com'",
        "\"bob@x.com\"",
        "“bob@x.com”",
        "‘bob@x.com’",
        "bob@x.com.",
        "<'bob@x.com'>",
        "<mailto:bob@x.com>",
        "mailto:bob@x.com",
        "<MAILTO:bob@x.com.>",
    ] {
        assert_eq!(addresses(copied), [Address::email("bob@x.com")], "{copied}");
        assert_eq!(typed(copied), ["bob@x.com"], "{copied}");
    }
    assert_eq!(typed("Write to 'bob@x.com' ann@x.com."), ["Write to <bob@x.com>", "ann@x.com"]);
    // Part of the address, where they don't go around it.
    for kept in ["'bob@x.com", "o'neil@x.com", "\"b.ob\"@x.com"] {
        assert_eq!(addresses(kept), [Address::email(kept)], "{kept}");
    }
}

/// The entries typed in `raw`: each address as it is written, and the words that name none as they
/// are.
fn typed(raw: &str) -> Vec<String> {
    typed_entries(raw)
        .into_iter()
        .map(|(range, entry)| match entry {
            Typed::Address(address) => address.to_string(),
            Typed::Unreadable(words) => {
                assert_eq!(raw[range], words, "where it stands");
                format!("? {words}")
            }
        })
        .collect()
}

#[test]
fn addresses_typed_or_pasted_apart_by_spaces_alone_are_each_an_entry() {
    assert_eq!(typed("a@x.com b@y.com\tc@z.com"), ["a@x.com", "b@y.com", "c@z.com"]);
    assert_eq!(typed("Jane Doe jane@x.com, bob@y.com"), ["Jane Doe <jane@x.com>", "bob@y.com"]);
    assert_eq!(
        typed("Jane <jane@x.com> Bob <bob@y.com> nok@z.com"),
        ["Jane <jane@x.com>", "Bob <bob@y.com>", "nok@z.com"]
    );
    assert_eq!(typed("\"Doe, Jane\" <jane@x.com> 'bob@y.com'"), ["\"Doe, Jane\" <jane@x.com>", "bob@y.com"]);
    assert_eq!(typed("a@x.com and Ploy"), ["a@x.com", "? and Ploy"], "no one is left out unseen");
}

#[test]
fn a_list_apart_by_semicolons_keeps_the_commas_in_its_names() {
    assert_eq!(
        typed("Doe, Jane <jane@x.com>; Smith, Bob <bob@y.com>"),
        ["\"Doe, Jane\" <jane@x.com>", "\"Smith, Bob\" <bob@y.com>"]
    );
    assert_eq!(typed("a@x.com, Bob <bob@y.com>; c@z.com"), ["a@x.com", "Bob <bob@y.com>", "c@z.com"]);
    assert_eq!(typed("Doe, Jane <jane@x.com>"), ["? Doe", "Jane <jane@x.com>"], "a comma alone starts the next entry");
    assert_eq!(typed("Team: a@x.com, b@y.com;"), ["a@x.com", "b@y.com"]);
}

#[test]
fn an_address_not_yet_typed_in_full_is_words() {
    assert_eq!(typed("ploy@"), ["? ploy@"]);
    assert_eq!(typed("Ploy <ploy@>, Nok"), ["? Ploy <ploy@>", "? Nok"]);
    assert_eq!(typed("root@localhost"), ["root@localhost"], "a server of one's own needs no dot");
    assert!(typed(" , ;").is_empty());
}

#[test]
fn an_address_is_named_after_brackets_that_hold_none() {
    assert_eq!(typed("Jane <home> <jane@x.com> bob@y.com"), ["\"Jane <home>\" <jane@x.com>", "bob@y.com"]);
    assert_eq!(typed("\"Jane <home>\" <jane@x.com> bob@y.com"), ["\"Jane <home>\" <jane@x.com>", "bob@y.com"]);
    assert_eq!(typed("<oops> bob@y.com <"), ["\"<oops>\" <bob@y.com>", "? <"]);
}

#[test]
fn a_crafted_field_is_read_in_one_pass() {
    parse_typed(&"(".repeat(1_000_000));
    parse_typed(&format!("a@b{}", "(x)(".repeat(250_000)));
    // Read again from its start at each word, any of these would take minutes.
    for word in
        ["x> ", "<a b@c.d> ", "\"<a> ", "(<a@b.c ", "\"(\\", "<a@b.c, ", ")\"<,", "<x> <a@b.c> ", "< a@b.c > > "]
    {
        typed_entries(&word.repeat(200_000));
    }
}

#[test]
fn an_address_copied_with_marks_no_one_sees_is_the_address_it_shows() {
    // As Outlook and web pages copy them: between marks of direction, or behind a zero-width space.
    let copied = ["\u{202A}ploy@example.com\u{202C}", "\u{200B}ploy@example.com", "ploy@example.com\u{FEFF}"];
    for copied in copied {
        let named = |typed: Vec<Typed>| typed.into_iter().filter_map(Typed::address).collect::<Vec<_>>();
        assert_eq!(named(parse_typed(copied)), [Address::email("ploy@example.com")], "{copied:?}");
        let typed = typed_entries(copied).into_iter().map(|(_, typed)| typed).collect();
        assert_eq!(named(typed), [Address::email("ploy@example.com")], "{copied:?}");
        let bracketed = format!("Ploy <{copied}>");
        assert_eq!(named(parse_typed(&bracketed)), [Address::new("Ploy", "ploy@example.com")]);
    }
    // A name keeps the joiners its script and its emoji are written with.
    let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}";
    let typed = parse_typed(&format!("{family} <ploy@example.com>"));
    assert_eq!(typed, [Typed::Address(Address::new(family, "ploy@example.com"))]);
}
