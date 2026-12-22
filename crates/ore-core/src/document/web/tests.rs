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
