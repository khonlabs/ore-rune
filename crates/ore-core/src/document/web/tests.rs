use super::*;

/// The addresses `web_addresses` finds in `text`.
fn found(text: &str) -> Vec<&str> {
    web_addresses(text).map(|range| &text[range]).collect()
}

#[test]
fn addresses_are_found_from_their_scheme_to_the_space_after() {
    assert_eq!(found("See https://x.example/a?b=1&c=2 <now>"), ["https://x.example/a?b=1&c=2"]);
    assert_eq!(found("<https://x.example>"), ["https://x.example"], "a bracket ends one");
    assert!(found("no links, http: or https:// alone").is_empty());
}

#[test]
fn sentence_punctuation_is_not_part_of_an_address() {
    assert_eq!(found("Go to https://x.example/a."), ["https://x.example/a"]);
    assert_eq!(found("(see https://x.example/a)."), ["https://x.example/a"]);
    assert_eq!(
        found("https://en.wikipedia.org/wiki/Rust_(language)"),
        ["https://en.wikipedia.org/wiki/Rust_(language)"]
    );
    assert_eq!(found("[http://x.example/[1]]"), ["http://x.example/[1]"]);
    assert_eq!(found("ดู https://x.example/ไทย, แล้ว http://y.example!"), ["https://x.example/ไทย", "http://y.example"]);
}

#[test]
fn punctuation_no_space_goes_before_ends_an_address() {
    for text in [
        "见https://x.example/a，谢谢",
        "（https://x.example/a）",
        "「https://x.example/a」です。",
        "“https://x.example/a”",
    ] {
        assert_eq!(found(text), ["https://x.example/a"], "{text}");
    }
    assert_eq!(
        found("https://x.example/a。https://y.example/東京。"),
        ["https://x.example/a", "https://y.example/東京"]
    );
}

#[test]
fn a_long_run_of_brackets_is_trimmed_in_one_pass() {
    let text = format!("https://x.example/{}", ")".repeat(200_000));
    assert_eq!(found(&text), ["https://x.example/"]);
}

#[test]
fn a_mark_no_one_sees_ends_an_address() {
    assert_eq!(found("ดูที่ https://x.example/a\u{200B}ครับ"), ["https://x.example/a"], "a zero-width space parts words");
    assert_eq!(found("\u{202A}https://x.example/a\u{202C}, thanks"), ["https://x.example/a"]);
}

/// The links `typed_links` finds in `text`: how each is written, and where it goes.
fn linked(text: &str) -> Vec<(&str, String)> {
    typed_links(text).into_iter().map(|link| (&text[link.range], link.href.as_str().to_owned())).collect()
}

#[test]
fn an_address_without_its_scheme_is_a_link_to_where_it_means() {
    let to = |written, href: &str| (written, href.to_owned());
    assert_eq!(
        linked("See www.x.example/a?b=1, https://y.example or (WWW.z.example)."),
        [
            to("www.x.example/a?b=1", "http://www.x.example/a?b=1"),
            to("https://y.example", "https://y.example"),
            to("WWW.z.example", "http://WWW.z.example"),
        ]
    );
    assert_eq!(linked("ดูที่www.x.exampleได้เลย"), [to("www.x.example", "http://www.x.example")], "no space parts them");
    for none in ["www.", "www.example", "www..x.example", "awww.x.example", "a.www.x.example", "www.-x.example", "www"]
    {
        assert_eq!(linked(none), [], "{none}");
    }
}

#[test]
fn a_mail_address_is_a_link_to_write_to_it() {
    let to = |written, href: &str| (written, format!("mailto:{href}"));
    let text = "Ask 'ann@x.example', <bob+ore@x.example>, *o'neil@x.example* or mailto:a&b=c@x.example.";
    assert_eq!(
        linked(text),
        [
            to("ann@x.example", "ann@x.example"),
            to("bob+ore@x.example", "bob+ore@x.example"),
            to("o'neil@x.example", "o'neil@x.example"),
            to("a&b=c@x.example", "a%26b%3Dc@x.example"),
        ]
    );
    assert_eq!(linked("ถามploy@x.exampleได้"), [to("ploy@x.example", "ploy@x.example")], "no space parts Thai words");
    assert_eq!(linked("www.bob@x.example"), [to("www.bob@x.example", "www.bob@x.example")]);
    assert_eq!(linked("https://x.example/@bob@y.example").len(), 1, "a part of a web address is no link of its own");
    for none in
        ["@bob", "a@b", "a@@x.example", "a@x.example@y", "éric@x.example", "a@bé.example", "a@1.2", "a@x..example"]
    {
        assert_eq!(linked(none), [], "{none}");
    }
}

#[test]
fn links_are_found_in_one_pass() {
    for piece in ["กwww.", ",www.x", "www.a.b,", "a@", "@a.b", "a@b.cc,", "w@w."] {
        typed_links(&piece.repeat(200_000));
    }
}
