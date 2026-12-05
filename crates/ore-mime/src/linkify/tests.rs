use super::*;

/// The addresses `links` finds in `text`.
fn found(text: &str) -> Vec<&str> {
    links(text).map(|range| &text[range]).collect()
}

#[test]
fn links_web_addresses_and_escapes_the_rest() {
    assert_eq!(
        to_html("See https://x.example/a?b=1&c=2 <now> \"ok\""),
        "See <a href=\"https://x.example/a?b=1&amp;c=2\">https://x.example/a?b=1&amp;c=2</a> &lt;now&gt; &quot;ok&quot;"
    );
    // Found before escaping: the bracket ends the address.
    assert_eq!(to_html("<https://x.example>"), "&lt;<a href=\"https://x.example\">https://x.example</a>&gt;");
    assert_eq!(to_html("no links, http: or https:// alone"), "no links, http: or https:// alone");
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
fn a_long_run_of_brackets_is_trimmed_in_one_pass() {
    let text = format!("https://x.example/{}", ")".repeat(200_000));
    assert_eq!(found(&text), ["https://x.example/"]);
}
