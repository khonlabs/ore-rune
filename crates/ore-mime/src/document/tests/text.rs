//! How words are read: their paragraphs and lines, their emphasis, their links and their spaces.

use super::*;

#[test]
fn paragraphs_stand_apart_and_divs_sit_on_lines() {
    assert_eq!(outline("<p>One</p><p>Two</p>"), "p: One\n¶\np: Two");
    assert_eq!(outline("<div>Line 1</div><div>Line 2</div>"), "p: Line 1⏎Line 2");
    // An empty line written as a `div` holding a `br` (Gmail, Apple Mail) stays an empty line.
    assert_eq!(outline("<div>a</div><div><br></div><div>b</div>"), "p: a⏎⏎b");
    // A `br` at the end of a block adds no line of its own.
    assert_eq!(outline("<div>a<br></div><div>b</div>"), "p: a⏎b");
    assert_eq!(outline("one<br>two<br><br>three"), "p: one⏎two⏎⏎three");
    assert_eq!(outline("Before<p>Inside</p>After"), "p: Before\n¶\np: Inside\n¶\np: After");
}

#[test]
fn an_empty_line_written_as_a_paragraph_holding_a_line_break_stays_an_empty_line() {
    // Mail written a paragraph a line, none of them with room between: the empty ones are lines.
    let lines = r#"<p style="margin:0">Dear Ploy,</p><p style="margin:0"><br></p><p style="margin:0">Thank you.</p>"#;
    assert_eq!(outline(lines), "p: Dear Ploy,\np: \u{a0}\np: Thank you.");
    let spaced = "<p>a</p><p><span><br></span></p><p>b</p>";
    assert_eq!(outline(spaced), "p: a\n¶\np: \u{a0}\n¶\np: b");
    // An empty paragraph holds no line, as on the web.
    assert_eq!(outline("<p>a</p><p></p><p>b</p>"), "p: a\n¶\np: b");
}

#[test]
fn whitespace_reads_as_one_space() {
    assert_eq!(outline("  Hello \n\t  world  "), "p: Hello world");
    assert_eq!(outline("<p>\n  Hello\n</p>"), "p: Hello");
    // A no-break space is kept. A paragraph of nothing but no-break spaces and padding that takes
    // no room is a blank line, as a browser draws it; one of collapsed whitespace is nothing.
    assert_eq!(outline("a&nbsp;&nbsp;b<p>&nbsp;&zwnj;&#847;&#8203;</p>"), "p: a\u{a0}\u{a0}b\n¶\np: \u{a0}");
    assert_eq!(outline("a<p> \n </p>b"), "p: a\n¶\np: b");
    // Text at no size takes no room, nor do margins measured by it.
    assert_eq!(outline("a<p style=\"font-size:0\">hidden&nbsp;</p>b"), "p: a\np: b");
    // Spaces beside pictures share their line.
    assert_eq!(
        outline("<p>&nbsp;<img src=\"cid:a\">&nbsp;<img src=\"cid:b\">&nbsp;</p>"),
        "p: \u{a0}{img cid:a}\u{a0}{img cid:b}\u{a0}"
    );
    assert_eq!(outline("<b>Hello</b> world, <i>again</i>!"), "p: **Hello** world, _again_!");
}

#[test]
fn keeps_emphasis() {
    assert_eq!(
        outline("<strong>b</strong> <em>i</em> <u>u</u> <s>s</s> <code>c</code> <b><i>bi</i></b>"),
        "p: **b** _i_ __u__ ~~s~~ `c` **_bi_**"
    );
    assert_eq!(
        outline(
            "<span style=\"font-weight:700\">w</span> <span style=\"font-style: italic\">i</span> \
             <span style=\"text-decoration: underline\">u</span> <b><span style=\"font-weight: normal\">n</span></b>"
        ),
        "p: **w** _i_ __u__ n"
    );
}

#[test]
fn links_go_to_web_mail_and_phone_addresses_only() {
    assert_eq!(
        outline("Visit <a href=\"https://x.example/a?b=1&amp;c=2\">the site</a>."),
        "p: Visit [the site](https://x.example/a?b=1&c=2)."
    );
    assert_eq!(outline("<a href=\"mailto:a@x.com\">Write</a>"), "p: [Write](mailto:a@x.com)");
    assert_eq!(outline("<a href=\"tel:+66 2 123 4567\">Call</a>"), "p: [Call](tel:+6621234567)");
    for href in ["javascript:alert(1)", "/relative", "#top", "file:///etc/passwd", "sms:123", "tel:12", ""] {
        assert_eq!(outline(&format!("<a href=\"{href}\">text</a>")), "p: text", "{href}");
    }
    // A link starting inside another ends the first, as in a browser.
    assert_eq!(
        outline("<a href=\"https://a.example\">one <a href=\"https://b.example\">two</a></a>"),
        "p: [one ](https://a.example)[two](https://b.example)"
    );
}

#[test]
fn a_link_around_blocks_links_each_of_them() {
    assert_eq!(
        outline("<a href=\"https://x.example\"><p>Title</p><p>Summary</p></a>"),
        "p: [Title](https://x.example)\n¶\np: [Summary](https://x.example)"
    );
}

#[test]
fn web_addresses_written_as_text_become_links() {
    assert_eq!(outline("<p>See https://x.example/a.</p>"), "p: See [https://x.example/a](https://x.example/a).");
    // An address inside a link already is not linked twice.
    assert_eq!(
        outline("<a href=\"https://t.example/1\">https://x.example</a> and http://y.example"),
        "p: [https://x.example](https://t.example/1) and [http://y.example](http://y.example)"
    );
}

#[test]
fn headings_and_preformatted_text() {
    assert_eq!(
        outline("<h1>Big</h1><h3>Small <b>bold</b></h3>text"),
        "h1: **Big**\n¶18.765625\nh3: **Small ****bold**\n¶16.375\np: text"
    );
    // The line break right after `<pre>` is not part of its text; the rest is kept as written, a tab
    // as the spaces to the next of its stops.
    assert_eq!(outline("<pre>\n  a  b\r\n\tc\n</pre>"), "pre: `  a  b⏎        c`");
    assert_eq!(outline("<pre>ab\tc\td</pre>"), "pre: `ab      c       d`");
    assert_eq!(outline("<div style=\"white-space: pre-wrap\">one  two\r\nthree</div>"), "p: one  two⏎three");
}

#[test]
fn a_page_sets_the_weight_of_its_headings_and_heading_cells() {
    // Bold is a browser's default for them, which the page's own weight replaces.
    assert_eq!(
        outline("<h1 style=\"font-weight: 400\">Hi <strong>Ann</strong>, new jobs</h1>"),
        "h1: Hi **Ann**, new jobs"
    );
    assert_eq!(
        outline("<table><tr><th style=\"font-weight: normal\">Plain</th><th>Bold</th></tr></table>"),
        "table of 2 apart 2\n  th{align center, pad 1 1 1 1}(p: Plain) | th{align center, pad 1 1 1 1}(p: **Bold**)"
    );
}

#[test]
fn lines_in_other_sizes_are_paragraphs_of_their_own_touching() {
    // Each line as tall as its own text, as a browser sets the lines of a figure under its label.
    assert_eq!(
        outline(
            "<div style=\"font-size:13px\">Releases</div><div style=\"font-size:28px\">14</div>\
             <div style=\"font-size:13px\">4 more<br>than October</div>"
        ),
        "p: Releases\np: 14\np: 4 more⏎than October"
    );
    // Within one block, lines are its paragraph's, whatever their sizes.
    assert_eq!(outline("Hi Nok,<br><br><big>Your month</big>"), "p: Hi Nok,⏎⏎Your month");
}

#[test]
fn outlook_paragraphs_sit_on_lines() {
    // Outlook's own sheet takes its paragraphs' margins away.
    assert_eq!(
        outline(
            "<style>p.MsoNormal, li.MsoNormal { margin: 0cm; font-size: 11.0pt }</style>\
             <p class=MsoNormal>Hi Ploy,<o:p></o:p></p><p class=MsoNormal><o:p>&nbsp;</o:p></p>\
             <p class=MsoNormal>Thanks<o:p></o:p></p>"
        ),
        "p: Hi Ploy,\np: \u{a0}\np: Thanks"
    );
    assert_eq!(outline("<p style=\"margin:0\">a</p><p style=\"margin: 0 0 0 0\">b</p>"), "p: a\np: b");
}

#[test]
fn gmails_own_blank_lines_each_stay_one_empty_line() {
    // Gmail writes a message as a greeting, a `<div><br></div>`, then a paragraph a line, the empty
    // ones holding a line break, some in a span. The `<div><br></div>` is a blank line after the
    // greeting's, in its paragraph.
    let gmail = concat!(
        r#"<div dir="ltr">Dear Ploy,<div><br></div><div>"#,
        r#"<p dir="auto" style="margin:0px">First.</p><p dir="auto" style="margin:0px"><br></p>"#,
        r#"<p style="margin:0px">Second.</p><p style="margin:0px"><br></p>"#,
        r#"<p style="margin:0px">Third.</p>"#,
        r#"<p style="margin:0px"><span style="background-color:transparent"><br></span></p>"#,
        r#"<p style="margin:0px"><span style="background-color:transparent">Fourth.</span></p>"#,
        r#"<p style="margin:0px"><br></p><p style="margin:0px">Thanks,</p><p style="margin:0px">Me</p>"#,
        "</div></div>\r\n",
    );
    assert_eq!(
        outline(gmail),
        "p: Dear Ploy,⏎\u{a0}\np: First.\np: \u{a0}\np: Second.\np: \u{a0}\np: Third.\np: \u{a0}\np: Fourth.\np: \u{a0}\np: Thanks,\np: Me"
    );
}

#[test]
fn small_capitals_are_capitals_in_smaller_type() {
    let html = "<p style=\"font-variant:small-caps\">Orchard <span style=\"font-variant:normal\">News</span></p>";
    let document = from_html(html);
    let text = document.blocks.iter().find_map(Block::text).expect("a paragraph");
    let small: Vec<_> = text.styles().iter().filter(|run| run.style.case.is_some()).collect();
    let [run] = small[..] else { panic!("one run of them: {small:?}") };
    assert_eq!((&text.content()[run.range.clone()], run.style.case), ("rchard", Some(Case::Upper)));
    assert!(run.style.size.is_some_and(|size| size < Px::new(READING)), "{:?}", run.style.size);
}

#[test]
fn a_window_has_the_ink_of_what_a_page_says_is_the_windows() {
    // As Outlook writes its letters: dark ink on a dark page would be unread.
    let html = "<p style=\"color:windowtext\">Hi</p><table style=\"border-collapse:collapse\"><tr>\
                <td style=\"border:solid windowtext 1.0pt\">Bed</td></tr></table>";
    let document = from_html(html);
    assert_eq!(document.color_scheme(), None);
}

#[test]
fn a_letter_in_the_colours_its_mail_program_writes_reads_in_the_readers() {
    let web = r##"<html><head><style type="text/css" style="display:none"> P {margin-top:0;margin-bottom:0;} </style></head>
        <body dir="ltr"><div class="elementToProof" style="font-family: Aptos, Calibri, sans-serif; font-size: 12pt;
        color: rgb(0, 0, 0);">Hi Nok,</div><hr style="display:inline-block;width:98%"><div id="divRplyFwdMsg"><font
        face="Calibri, sans-serif" style="font-size:11pt" color="#000000"><b>From:</b> Nok</font></div></body></html>"##;
    let desktop = r##"<html><head><style><!-- a:link, span.MsoHyperlink {color:#0563C1; text-decoration:underline;}
        --></style></head><body lang="TH" link="#0563C1" vlink="#954F72"><p class="MsoNormal"><span
        style="font-size:11.0pt;color:black">See <a href="https://ore.example/">the plan</a></span></p><div
        style="border:none;border-top:solid #E1E1E1 1.0pt;padding:3.0pt 0cm 0cm 0cm"><p class="MsoNormal"><b>From:</b>
        Nok</p></div></body></html>"##;
    let thunderbird = r##"<html><body bgcolor="#FFFFFF" text="#000000"><p>Hi <a href="https://ore.example/">you</a></p></body></html>"##;
    let yahoo =
        r##"<div style="font-size:13px;"><div>Hi</div><div style="color:#26282a;">On Monday, Nok wrote:</div></div>"##;
    for html in [web, desktop, thunderbird, yahoo] {
        let letter = from_html(html);
        assert_eq!(letter.color_scheme(), None, "{html}");
    }
    // Nothing of it is a design's own that the person chose a colour for.
    assert_eq!(from_html(&web.replace("rgb(0, 0, 0)", "rgb(192, 0, 0)")).color_scheme(), Some(ColorScheme::Light));
}
