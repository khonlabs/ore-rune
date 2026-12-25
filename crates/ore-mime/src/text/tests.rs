use super::*;

/// Mail as senders write it: documents with a head, Gmail and Outlook bodies, newsletters, Thai
/// text, entities; each with the text its page shows.
const CORPUS: [(&str, &str); 11] = [
    (
        r##"<!DOCTYPE html><html><head><meta charset="utf-8"><title>Your receipt</title>
<style type="text/css">body { font-family: -apple-system; } td > p { margin: 0 }</style></head>
<body><table width="100%" cellpadding="0"><tr><td><h1>Receipt</h1></td></tr>
<tr><td><p>Order&nbsp;ID: <b>MXK2</b></p><p>Total &amp; tax: &#36;12.99</p></td></tr>
<tr><td>Questions? Visit <a href="https://example.com/help?a=1&amp;b=2">Support</a>.</td></tr></table>
<p style="color:#888">&copy; 2026 Example Inc. All rights reserved.</p></body></html>"##,
        "Receipt\nOrder ID: MXK2\nTotal & tax: $12.99\nQuestions? Visit Support.\n© 2026 Example Inc. All rights reserved.",
    ),
    (
        concat!(
            r#"<div dir="ltr">Hi Ploy,<div><br></div><div>Thanks for the notes &ndash; see you Monday.</div></div><br>"#,
            r#"<div class="gmail_quote"><div dir="ltr" class="gmail_attr">On Mon, 12 Oct 2026 at 09:00, Jane &lt;<a "#,
            r#"href="mailto:jane@x.com">jane@x.com</a>&gt; wrote:<br></div><blockquote class="gmail_quote" style="margin:0px "#,
            r#"0px 0px 0.8ex;border-left:1px solid rgb(204,204,204)"><div dir="ltr">Agenda attached.</div></blockquote></div>"#,
        ),
        "Hi Ploy,\n\nThanks for the notes – see you Monday.\n\nOn Mon, 12 Oct 2026 at 09:00, Jane <jane@x.com> wrote:\nAgenda attached.",
    ),
    (
        r##"<html xmlns:o="urn:schemas-microsoft-com:office:office"><head><meta name=Generator content="Microsoft Word 15">
<!--[if gte mso 9]><xml><o:OfficeDocumentSettings></o:OfficeDocumentSettings></xml><![endif]-->
<style><!-- p.MsoNormal { margin:0cm; } --></style></head><body lang=EN-US link="#0563C1">
<div class=WordSection1><p class=MsoNormal>Hello team,<o:p></o:p></p><p class=MsoNormal><o:p>&nbsp;</o:p></p>
<p class=MsoNormal>The build is green.<o:p></o:p></p></div></body></html>"##,
        "Hello team,\n \nThe build is green.",
    ),
    (
        concat!(
            "<h1>ข่าวสารประจำสัปดาห์</h1><p>สวัสดีครับ&nbsp;ทุกท่าน</p><ul><li>ประชุมวันจันทร์</li><li>ส่งรายงาน&hellip;</li></ul>",
            "<h2>กำหนดการ</h2><blockquote><p>&ldquo;งานต้องเสร็จ&rdquo;</p></blockquote><h6>ท้ายจดหมาย</h6>",
        ),
        "ข่าวสารประจำสัปดาห์\nสวัสดีครับ ทุกท่าน\nประชุมวันจันทร์\nส่งรายงาน…\nกำหนดการ\n“งานต้องเสร็จ”\nท้ายจดหมาย",
    ),
    (
        concat!(
            r#"<script type="application/ld+json">{"@context": "http://schema.org", "@type": "EmailMessage"}</script>"#,
            r#"<div><img src="https://x/logo.png" alt="Logo" width="120"></div><div>Your package has shipped.</div>"#,
            r#"<!-- tracking pixel --><img src="https://x/p.gif" width="1" height="1">"#,
        ),
        "Your package has shipped.",
    ),
    (
        "<P>First paragraph</P><P>Second<BR>line<BR/>three<br />four</P><DIV>Done</DIV>",
        "First paragraph\nSecond\nline\nthree\nfour\nDone",
    ),
    (
        "<p>Use &lt;b&gt;bold&lt;/b&gt; and &quot;quotes&quot; &mdash; it&#39;s &#x2014; fine&apos;s</p>",
        "Use <b>bold</b> and \"quotes\" — it's — fine's",
    ),
    (
        "<header>Top</header><section><h3>Title</h3><p>Body</p></section><footer>Bottom</footer>",
        "Top\nTitle\nBody\nBottom",
    ),
    ("<table><tr><td>A</td><td>B</td></tr><tr><td>C</td><td>D</td></tr></table>", "A B\nC D"),
    ("plain text with no markup at all", "plain text with no markup at all"),
    ("", ""),
];

#[test]
fn reads_mail_as_its_page_reads() {
    for (html, text) in CORPUS {
        assert_eq!(plain_text(html), text, "{html}");
    }
}

#[test]
fn cells_whitespace_and_entities_read_as_on_the_page() {
    let table = "<table><tr><td>Shipping</td><td>Free</td></tr></table><p>Caf&eacute; &reg;</p>";
    assert_eq!(plain_text(table), "Shipping Free\nCafé ®");
    assert_eq!(plain_text("<p>\n   Hello\n   world\n</p>"), "Hello world");
    assert_eq!(plain_text("<pre>a  b\n  c</pre>after"), "a  b\n  c\nafter");
}

#[test]
fn reads_html_structure() {
    let html = "<head><title>T</title></head><SCRIPT>if (a < b) {}</script ><div>a</div><br/>b<head_x>c</p >";
    assert_eq!(plain_text(html), "a\n\nbc");
    assert_eq!(plain_text("<SCRIPT>x</script >a"), "a");
    assert_eq!(plain_text("a<header>b</header>c"), "a\nb\nc");
    assert_eq!(plain_text("x</P >d<br/>e"), "x\nd\ne");
    assert_eq!(plain_text("a<style>p{}</style  >b<style>c"), "a bc");
}

#[test]
fn reads_markup_as_a_browser_would() {
    // A `<` that can't start a tag is text, instead of hiding everything up to the next `>`.
    assert_eq!(plain_text("a < b and c > d"), "a < b and c > d");
    assert_eq!(plain_text("I <3 mail"), "I <3 mail");
    // A comment ends at `-->`, not at a `>` inside it; Outlook-only blocks are comments too.
    assert_eq!(plain_text("<!-- a > b -->x"), "x");
    assert_eq!(plain_text("<!--[if mso]>Outlook<![endif]-->Rest"), "Rest");
    assert_eq!(plain_text("<!--[if !mso]><!-->Shown<!--<![endif]-->"), "Shown");
    assert_eq!(plain_text("a<!-->b<!--->c"), "abc");
    // A `<br>` with attributes still breaks the line.
    assert_eq!(plain_text("x<br class=\"y\">z"), "x\nz");
    // An unclosed comment, element or tag keeps the text after it.
    assert_eq!(plain_text("<!-- open>a"), "a");
    assert_eq!(plain_text("<style>a"), "a");
    assert_eq!(plain_text("a<b"), "a<b");
    assert_eq!(plain_text("a<"), "a<");
}

#[test]
fn decodes_entities_once() {
    assert_eq!(decode_entities("&#X41;&#x42;&#67;"), "ABC");
    assert_eq!(decode_entities("&#38;amp; &amp;lt;"), "&amp; &lt;");
    assert_eq!(decode_entities("&NBSP;&Amp;&unknown; &amp &#; &#xZZ;"), " &&unknown; &amp &#; &#xZZ;");
    // References that name no character are dropped.
    assert_eq!(decode_entities("a&#xD800;b&#99999999999;c&#0;d"), "abcd");
    assert_eq!(decode_entities("&Eacute;&eacute; &frac12; &thetasym; &raquo;&shy;"), "Éé ½ ϑ »");
    assert_eq!(decode_entities("&ldquo;ok&rdquo; &hellip; &zwnj;x &#3585;&#x0E02;"), "“ok” … x กข");
    assert_eq!(
        decode_entities("ploy&commat;ore&period;example &lang;x&rang; &NotEqualTilde;"),
        "ploy@ore.example ⟨x⟩ ≂̸"
    );
    assert_eq!(decode_entities("&CounterClockwiseContourIntegral;&notit; &not; &g;"), "∳&notit; ¬ &g;");
    assert!(matches!(decode_entities("no entities"), Cow::Borrowed("no entities")));
}

/// A message without a text part, as a reply quotes it: each level of the conversation it quotes
/// keeps its ">", as Gmail, Apple Mail and Thunderbird set it in blockquotes.
#[test]
fn quoted_text_marks_each_blockquote_level() {
    let gmail = concat!(
        r#"<div dir="ltr">Sounds good.<br><br>Pat</div><br><div class="gmail_quote"><div dir="ltr" class="gmail_attr">"#,
        r#"On Tue, 17 Nov 2026 at 10:00, Alex &lt;alex@x.com&gt; wrote:<br></div><blockquote class="gmail_quote">"#,
        r#"<div dir="ltr">Friday at 3?</div><br><div class="gmail_quote">On Mon, 16 Nov 2026 at 09:00, Pat wrote:<br>"#,
        r#"<blockquote class="gmail_quote">Can we meet?</blockquote></div></blockquote></div>"#,
    );
    assert_eq!(
        quoted_text(gmail),
        "Sounds good.\n\nPat\n\nOn Tue, 17 Nov 2026 at 10:00, Alex <alex@x.com> wrote:\n> Friday at 3?\n>\n\
         > On Mon, 16 Nov 2026 at 09:00, Pat wrote:\n>> Can we meet?"
    );
    // Search and previews read the same markup without marks.
    assert_eq!(
        plain_text(gmail),
        "Sounds good.\n\nPat\n\nOn Tue, 17 Nov 2026 at 10:00, Alex <alex@x.com> wrote:\nFriday at 3?\n\n\
         On Mon, 16 Nov 2026 at 09:00, Pat wrote:\nCan we meet?"
    );
}

#[test]
fn quoted_text_marks_every_line_of_a_quote_and_no_other() {
    // Paragraphs and preformatted lines alike, blank ones too; the text after the quote is not in it.
    let html = "<blockquote><p>a</p><p>b  c</p><pre>d\n\ne</pre></blockquote>after";
    assert_eq!(quoted_text(html), "> a\n> b c\n> d\n>\n> e\nafter");
    let nested = "<blockquote>a<br><br><blockquote>b<br><br>c</blockquote></blockquote>";
    assert_eq!(quoted_text(nested), "> a\n>\n>> b\n>>\n>> c");
    // A stray end tag doesn't take the level below none.
    assert_eq!(quoted_text("</blockquote>x<BLOCKQUOTE type=\"cite\">y</blockquote>z"), "x\n> y\nz");
    // Levels past the cap add no more marks.
    let deep = "<blockquote>".repeat(50) + "deep";
    assert_eq!(quoted_text(&deep), ">".repeat(MAX_QUOTE_LEVELS) + " deep");
    // Markup without a quote reads as it does for search.
    for (html, _) in CORPUS.iter().filter(|(html, _)| !html.contains("blockquote")) {
        assert_eq!(quoted_text(html), plain_text(html), "{html}");
    }
}

#[test]
fn readable_text_prefers_a_text_part_with_text() {
    assert_eq!(quotable_text(Some("> Plain"), Some("<blockquote>HTML</blockquote>")), "> Plain");
    assert_eq!(quotable_text(Some(" \r\n"), Some("<blockquote>HTML</blockquote>")), "> HTML");
    assert_eq!(quotable_text(None, None), "");
    assert_eq!(searchable_text(Some("Plain"), Some("<p>HTML</p>")), "Plain");
    assert_eq!(searchable_text(Some(" \r\n"), Some("<p>HTML</p>")), "HTML");
    assert_eq!(searchable_text(None, None), "");
}

/// Inputs that send naive scanners into quadratic work, and ones aimed at this scanner's own
/// searches ahead. Quadratic work on a megabyte would not finish here in a debug build.
#[test]
fn hostile_markup_reads_in_one_pass() {
    let units = ["<a", "<head>", "<script>x</scrip", "<style></style", "<!-- -- -", "< x", "<p class=a>x</p><br>"];
    for unit in units {
        let html = unit.repeat((1 << 20) / unit.len());
        assert!(plain_text(&html).len() <= html.len(), "{unit}");
    }
    let entities = "&#123456789&abcdefgh&#x".repeat(1 << 15);
    assert_eq!(plain_text(&entities), entities);
    for unit in ["<blockquote>x<br>", "<blockquote><br>", "<blockquote><pre>a\n\n</pre>"] {
        let html = unit.repeat((1 << 20) / unit.len());
        // Every line costs at most the capped marks.
        assert!(quoted_text(&html).len() <= html.len() * 2 * MAX_QUOTE_LEVELS, "{unit}");
    }
}

#[test]
fn snippet_joins_lines_skips_quotes_and_stops_at_the_limit() {
    let text = "Hi Ploy,\n\n  Lunch   at noon?\n> quoted\nOn Mon, Ploy wrote:\nold";
    assert_eq!(snippet(text, PREVIEW_LEN), "Hi Ploy, Lunch at noon?");
    assert_eq!(snippet(&"word ".repeat(100), 12), "word word wo");
    assert_eq!(snippet("ร้านราเมน\nเปิดถึงสี่ทุ่ม", PREVIEW_LEN), "ร้านราเมน เปิดถึงสี่ทุ่ม");
    assert_eq!(snippet("  On Mon, Ploy wrote:  \r\nold", PREVIEW_LEN), "");
    assert_eq!(snippet("Hi\r\n\r\n\tthere", PREVIEW_LEN), "Hi there");
    assert_eq!(snippet("  > quoted\u{2028}next", PREVIEW_LEN), "next");
}

/// Newsletters end the line they show in a list with characters no one sees, for what comes after
/// not to follow it there.
#[test]
fn snippet_leaves_out_what_pads_a_preview_line() {
    for padding in [
        "\u{34F} \u{200C} \u{A0} ",
        "\u{FEFF}\u{34F} ",
        " \u{200C}\u{200B}\u{200D}\u{200E}\u{200F}\u{FEFF}",
        "\u{AD}\u{A0}",
    ] {
        let text = format!("Your receipt is inside.\n{}\nHello Nok", padding.repeat(150));
        assert_eq!(snippet(&text, PREVIEW_LEN), "Your receipt is inside. Hello Nok", "{padding:?}");
    }
    // Those that shape a word stay in it.
    assert_eq!(snippet("👨\u{200D}👩\u{200D}👧 ครอบครัว", PREVIEW_LEN), "👨\u{200D}👩\u{200D}👧 ครอบครัว");
    assert_eq!(snippet("می\u{200C}خواهم", PREVIEW_LEN), "می\u{200C}خواهم");
}

/// Outlook and Gmail write the pictures and links of the page into its text part.
#[test]
fn snippet_leaves_out_what_stands_for_pictures_and_links() {
    for (text, preview) in [
        ("[cid:image001.png@01DB4A2E.5C1F]\n\nSee the plan above.", "See the plan above."),
        ("[image: Logo]\nHi Nok", "Hi Nok"),
        ("Hi [image: 👍] Nok", "Hi Nok"),
        ("Open in your browser<https://click.ore.example/?qs=0123456789>\nNews", "Open in your browser News"),
        ("Hi\n________________________________\nPloy", "Hi Ploy"),
        ("==========  \r\nNews", "News"),
    ] {
        assert_eq!(snippet(text, PREVIEW_LEN), preview, "{text}");
    }
    // What people write themselves, and what isn't closed on its line, stays.
    for text in [
        "[draft] Budget",
        "https://meet.ore.example/abc",
        "<https://ore.example/a>",
        "[cid:a",
        "--- a point",
        "a < b > c",
    ] {
        assert_eq!(snippet(text, PREVIEW_LEN), text);
    }
    let long = format!("Hi [cid:{}", "a".repeat(1_000_000));
    assert!(snippet(&long, PREVIEW_LEN).starts_with("Hi [cid:aaa"));
}

/// One character can hold any number of combining marks: the preview keeps a bounded number of
/// scalars.
#[test]
fn snippet_is_bounded_for_giant_characters() {
    let cluster = format!("a{}", "\u{301}".repeat(700));
    let text = vec![cluster.as_str(); 2_000].join("\n");
    let preview = snippet(&text, PREVIEW_LEN);
    assert_eq!(preview, cluster);
    assert!(preview.chars().count() <= 4 * PREVIEW_LEN);
    assert_eq!(snippet(&format!("a{}\nnext", "\u{301}".repeat(100_000)), PREVIEW_LEN), "");
}

/// One huge line is read only as far as the preview goes, and a long line that only starts like
/// an attribution is text.
#[test]
fn snippet_stops_inside_one_huge_line() {
    let huge = "a ".repeat(8_000_000);
    let preview = snippet(&huge, PREVIEW_LEN);
    assert!(preview.starts_with("a a a") && !preview.ends_with(' '));
    assert!(preview.chars().count() <= PREVIEW_LEN);
    let long = format!("On {} wrote:\nnext", "x".repeat(2_000));
    assert_eq!(snippet(&long, 5), "On xx");
}
