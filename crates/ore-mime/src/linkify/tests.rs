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

#[test]
fn a_line_keeps_the_spaces_html_would_show_as_one_or_none() {
    let line = |text: &str| {
        let mut html = String::new();
        line_into(text, 0..text.len(), &mut html);
        html
    };
    assert_eq!(line("Noon works for me."), "Noon works for me.", "one space between words is one in HTML too");
    assert_eq!(line("Yes.  Noon."), "Yes.&nbsp; Noon.", "breaking after the last of them, so no line starts in one");
    assert_eq!(line("a   b    c"), "a &nbsp; b&nbsp; &nbsp; c");
    assert_eq!(line(" one"), "&nbsp;one", "a line's first would not show");
    assert_eq!(line("  - two"), "&nbsp; - two");
    assert_eq!(line("   three"), "&nbsp;&nbsp; three");
    assert_eq!(line("\tif a < b"), "&nbsp; &nbsp; if a &lt; b", "a tab is four");
    assert_eq!(line("ก\tข"), "ก&nbsp; &nbsp; ข");
    assert_eq!(line("-- "), "--&nbsp;", "nor its last, which sets a signature apart");
    assert_eq!(line("so   "), "so&nbsp; &nbsp;");
    assert_eq!(line("  "), "&nbsp;&nbsp;");
}

#[test]
fn a_run_of_a_line_keeps_the_spaces_it_shares_with_its_neighbours() {
    // Two spaces, one on each side of where the runs meet: together they are two, not one.
    let mut html = String::new();
    line_into("a  b", 0..2, &mut html);
    html.push_str("<b>");
    line_into("a  b", 2..4, &mut html);
    html.push_str("</b>");
    assert_eq!(html, "a&nbsp;<b> b</b>");
}
