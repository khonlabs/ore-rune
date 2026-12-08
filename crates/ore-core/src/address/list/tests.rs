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
        "\"Jane <jane@x.com>, Bob <bob@y.com>",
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
