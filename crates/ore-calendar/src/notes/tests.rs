use super::*;

/// The runs of `text` in each style other than plain, as words.
fn styled(text: &Text) -> Vec<(&str, Style)> {
    text.styles().iter().map(|styled| (&text.content()[styled.range.clone()], styled.style)).collect()
}

/// The links of `text`, as the words they hold and where they go.
fn linked(text: &Text) -> Vec<(&str, &str)> {
    text.links().iter().map(|link| (&text.content()[link.range.clone()], link.href.as_str())).collect()
}

const PLAIN: Style = Style {
    bold: false,
    italic: false,
    underline: false,
    strike: false,
    code: false,
    color: None,
    background: None,
    size: None,
    line: None,
    unlined: false,
    case: None,
    tracking: None,
};
const BOLD: Style = Style { bold: true, ..PLAIN };
const ITALIC: Style = Style { italic: true, ..PLAIN };
const UNDERLINE: Style = Style { underline: true, ..PLAIN };

#[test]
fn plain_notes_stay_as_written_but_for_their_references() {
    let text = read("  Agenda:\n  1. Budget   review\r\n\nTom &amp; Jerry <3  ");
    assert_eq!(text.content(), "Agenda:\n  1. Budget   review\n\nTom & Jerry <3");
    assert!(text.styles().is_empty());
    assert_eq!(read("").content(), "");
}

#[test]
fn blocks_and_line_breaks_lay_notes_in_html_out_in_lines() {
    assert_eq!(words("<p>One</p><p>Two</p>"), "One\n\nTwo", "a blank line between paragraphs");
    assert_eq!(words("Line<br>break<br><br>gap"), "Line\nbreak\n\ngap");
    assert_eq!(
        words("<div><div>Nested</div></div><div>blocks</div>"),
        "Nested\nblocks",
        "a block in a block breaks once"
    );
    assert_eq!(words("<br><p>Starts</p><br>"), "Starts", "notes neither start nor end with a break");
    assert_eq!(words("<b>Ore</b>s and <a href=\"x\">links</a>"), "Ores and links", "inline tags run on");
    assert_eq!(words("<table><tr><td>a</td><td>b</td></tr><tr><td>c</td></tr></table>"), "a b\nc");
}

#[test]
fn spaces_run_together_but_a_line_break_written_out_stays() {
    assert_eq!(words("<b>Hi</b>   there,\t you"), "Hi there, you");
    assert_eq!(words("<b>Agenda</b>\n- one\n\n- two"), "Agenda\n- one\n\n- two", "as Google Calendar shows it");
    assert_eq!(words("<p>One</p>\n<p>Two</p>"), "One\n\nTwo", "a line break between blocks adds none");
    assert_eq!(words("a<br>\nb"), "a\nb", "nor one after a <br>");
    assert_eq!(words("<ul>\n  <li>a</li>\n  <li>b</li>\n</ul>"), "• a\n• b", "laid-out markup");
    assert_eq!(words("<i>a&nbsp;&nbsp;b</i>"), "a\u{a0}\u{a0}b", "non-breaking spaces stay");
}

#[test]
fn lists_take_bullets_and_numbers() {
    assert_eq!(words("Do:<ul><li>this</li><li>that</li></ul>Done"), "Do:\n• this\n• that\nDone");
    assert_eq!(words("<ol start=\"9\"><li>nine</li><li>ten</li></ol>"), "9. nine\n10. ten");
    assert_eq!(
        words("<ul><li>a<ol><li>one</li></ol></li><li>b</li></ul>"),
        "• a\n    1. one\n• b",
        "a list in a list is set in"
    );
}

#[test]
fn lists_nested_without_end_are_set_in_no_further_than_eight_deep() {
    let deep = format!("{}{}", "<ul>".repeat(2_000), "<li>x".repeat(2_000));
    let laid_out = words(&deep);
    assert!(laid_out.len() < deep.len() * 10, "{} bytes from {}", laid_out.len(), deep.len());
    assert!(laid_out.ends_with(&format!("\n{}• x", "    ".repeat(8))));
}

#[test]
fn styles_are_kept_and_run_on_across_spaces() {
    let text = read("<b>Bold <i>both</i></b> <u>under line</u> <strong>strong</strong>");
    assert_eq!(text.content(), "Bold both under line strong");
    assert_eq!(
        styled(&text),
        [
            ("Bold ", BOLD),
            ("both", Style { bold: true, italic: true, ..PLAIN }),
            ("under line", UNDERLINE),
            ("strong", BOLD),
        ]
    );
    assert_eq!(styled(&read("<em>a</em>")), [("a", ITALIC)]);
    assert_eq!(styled(&read("<h2>Heading</h2>text")), [("Heading", BOLD)], "headings are bold");
    assert_eq!(styled(&read("</b>a<b>b")), [("b", BOLD)], "a stray closing tag closes nothing");
}

#[test]
fn links_go_where_their_tags_say_and_addresses_written_out_link_too() {
    let text = read(
        "<a href=\"https://meet.example/abc\">Join the call</a> or see https://docs.example/a. \
         Mail <a href='mailto:ploy@example.com'>Ploy</a>",
    );
    assert_eq!(
        linked(&text),
        [
            ("Join the call", "https://meet.example/abc"),
            ("https://docs.example/a", "https://docs.example/a"),
            ("Ploy", "mailto:ploy@example.com"),
        ]
    );
    let plain = read("Notes: https://x.example/a\nand http://y.example");
    assert_eq!(
        linked(&plain),
        [("https://x.example/a", "https://x.example/a"), ("http://y.example", "http://y.example")]
    );
}

#[test]
fn phone_numbers_written_out_call_them() {
    let text = read("Dial in: +66 2 123 4567 (PIN 520 437 117#)<br>Front desk โทร 02-123-4567");
    assert_eq!(linked(&text), [("+66 2 123 4567", "tel:+6621234567"), ("02-123-4567", "tel:021234567")]);
    let text = read("<a href=\"tel:+1-800-555-0199\">Call us</a> at 1-800-555-0199");
    assert_eq!(linked(&text), [("Call us", "tel:+1-800-555-0199"), ("1-800-555-0199", "tel:18005550199")]);
}

#[test]
fn a_number_inside_an_address_or_a_link_is_theirs() {
    let text = read("https://x.example/call/0812345678 or <a href=\"https://y.example\">081-234-5678</a>");
    assert_eq!(
        linked(&text),
        [
            ("https://x.example/call/0812345678", "https://x.example/call/0812345678"),
            ("081-234-5678", "https://y.example"),
        ]
    );
}

#[test]
fn only_web_mail_and_phone_links_are_kept() {
    let text = read("<a href=\"javascript:alert(1)\">run</a> <a href=\"file:///etc\">file</a> <a>bare</a>");
    assert_eq!(text.content(), "run file bare");
    assert!(text.links().is_empty());
}

#[test]
fn an_address_inside_a_link_is_the_links_own() {
    let text = read("<a href=\"https://real.example\">https://shown.example</a>");
    assert_eq!(linked(&text), [("https://shown.example", "https://real.example")]);
    let text = read("<a href=\"https://x.example\">see <b>this</b> page</a>");
    assert_eq!(linked(&text), [("see this page", "https://x.example")], "a link runs across the styles in it");
}

#[test]
fn text_in_angle_brackets_that_is_no_tag_stays() {
    assert_eq!(
        words("<b>Ploy</b> &lt;ploy@example.com&gt; and Bob <bob@example.com>"),
        "Ploy <ploy@example.com> and Bob <bob@example.com>"
    );
    let text = read("<p>Join<https://meet.example/x></p>");
    assert_eq!(text.content(), "Join<https://meet.example/x>");
    assert_eq!(linked(&text), [("https://meet.example/x", "https://meet.example/x")]);
}

#[test]
fn what_is_not_read_is_dropped() {
    assert_eq!(words("<style>p { color: red }</style><p>Shown</p><script>hide()</script>"), "Shown");
    assert_eq!(words("a<!-- hidden > still -->b"), "ab");
    assert_eq!(words("<img src=x alt=pic><span class=\"x\">kept</span>"), "kept");
}

#[test]
fn references_other_programs_write_read_as_their_characters() {
    assert_eq!(words("9 &ndash; 11 &mdash; it&rsquo;s &ldquo;on&rdquo;&hellip;"), "9 – 11 — it’s “on”…");
    assert_eq!(words("R&D &unknown; &amp"), "R&D &unknown; &amp", "what stands for nothing stays");
}
