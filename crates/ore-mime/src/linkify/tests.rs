use super::*;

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
