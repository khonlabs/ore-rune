use ore_core::formatting::{Line, Mark};
use ore_core::{Body, Enclosed, Formatting, InlineImage, fixture};

use super::*;
use crate::{enclosing, formatted};

fn body(html: &str) -> Body {
    Body { html: Some(html.to_owned()), ..Body::default() }
}

fn taken(html: &str) -> TakenUp {
    taken_up(&body(html), &HashSet::new())
}

fn picture(content_id: &str) -> InlineImage {
    InlineImage { content_id: content_id.to_owned(), mime_type: "image/png".to_owned(), data: b"png"[..].into() }
}

/// What each mark of `formatting` is over in `text`.
fn marked<'t>(text: &'t str, formatting: &'t Formatting) -> Vec<(&'t str, &'t Mark)> {
    formatting.marks.iter().map(|marked| (&text[marked.range.clone()], &marked.mark)).collect()
}

#[test]
fn a_reply_begun_in_gmail_keeps_its_words_formatting_and_quote() {
    let said = taken(
        r#"<div dir="ltr">Hi <b>Ploy</b>,<div><br></div><div>see <a href="https://ore.example/plan">the plan</a> &amp;
        <span style="color:rgb(217,48,37)">hurry</span></div></div><br><div class="gmail_quote gmail_quote_container">
        <div dir="ltr" class="gmail_attr">On Mon, 7 Dec 2026 at 10:00, Ploy &lt;<a href="mailto:ploy@ore.example">ploy@ore.example</a>&gt; wrote:<br></div>
        <blockquote class="gmail_quote" style="margin:0px 0px 0px 0.8ex"><div>Shall we <i>meet</i>?</div><table><tr><td>a</td></tr></table></blockquote></div>"#,
    );
    assert_eq!(said.text, "Hi Ploy,\n\nsee the plan & hurry");
    assert_eq!(
        marked(&said.text, &said.formatting),
        [
            ("Ploy", &Mark::Bold),
            ("the plan", &Mark::Link("https://ore.example/plan".to_owned())),
            ("hurry", &Mark::Color("#d93025".to_owned())),
        ]
    );
    let quote = said.enclosure.expect("the conversation");
    assert_eq!(quote.kind, Enclosed::Quote);
    assert_eq!(quote.head, "On Mon, 7 Dec 2026 at 10:00, Ploy <ploy@ore.example> wrote:");
    assert!(quote.html.as_deref().is_some_and(|html| html.contains("<i>meet</i>") && html.contains("<table>")));
    assert!(quote.said.starts_with("Shall we meet?"), "{}", quote.said);
    assert!(!said.is_reduced, "all of it goes on here");
}

#[test]
fn a_forward_begun_in_gmail_keeps_what_it_carries_with_its_pictures_and_styles() {
    let html = r#"<div dir="ltr">For you</div><br><div class="gmail_quote"><div dir="ltr" class="gmail_attr">---------- Forwarded message ---------<br>From: <strong class="gmail_sendername">Ploy</strong> <span>&lt;ploy@ore.example&gt;</span><br>Subject: Menu<br></div><br><br><style>.m{color:red}</style><p class="m">Menu <img src="cid:Logo@x"></p></div>"#;
    let body = Body { images: vec![picture("logo@x"), picture("other@x")], ..body(html) };
    let said = taken_up(&body, &HashSet::new());
    assert_eq!(said.text, "For you");
    assert!(said.pictures.is_empty());
    let forwarded = said.enclosure.expect("what it carries");
    assert_eq!(forwarded.kind, Enclosed::Forward);
    assert_eq!(forwarded.head, "---------- Forwarded message ---------\nFrom: Ploy <ploy@ore.example>\nSubject: Menu");
    assert_eq!(forwarded.images, [picture("logo@x")]);
    let html = forwarded.html.expect("as it was written");
    assert!(html.starts_with("<style>") && html.contains("color") && html.contains("cid:logo@x"), "{html}");
    assert!(!html.contains("<br>"), "{html}");
}

#[test]
fn a_draft_filed_by_ore_reads_back_as_it_was() {
    let text = "Hi  there\n\none\ntwo\ngoes on\ninside\nfirst\nquoted\n[image: map] seen\n\nend";
    let at = |words: &str| {
        let start = text.find(words).expect("there");
        start..start + words.len()
    };
    let mark = |words: &str, mark: Mark| ore_core::formatting::Marked { range: at(words), mark };
    let formatting = Formatting {
        marks: vec![
            mark("there", Mark::Bold),
            mark("two", Mark::Link("https://ore.example/".to_owned())),
            mark("[image: map]", Mark::Picture { id: "ore_1_d1".to_owned(), width: Some(120) }),
            mark("end", Mark::Italic),
        ],
        lines: vec![
            Line::Paragraph,
            Line::Paragraph,
            Line::Bullet(0),
            Line::Bullet(0),
            Line::Continued,
            Line::Bullet(1),
            Line::Numbered(0),
            Line::Quote,
        ],
    };
    for kind in [Enclosed::Quote, Enclosed::Forward] {
        let mut enclosure = fixture::quote("On Mon, Ploy wrote:", "Lunch?");
        enclosure.kind = kind;
        if kind == Enclosed::Forward {
            enclosure.head = "---------- Forwarded message ----------\nFrom: Ploy".to_owned();
        }
        enclosure.html = Some("<p>Lunch? <img src=\"cid:logo@x\"></p>".to_owned());
        enclosure.images = vec![picture("logo@x")];
        let filed = Body {
            images: vec![picture("ore_1_d1"), picture("logo@x")],
            ..body(&enclosing::html(&formatted::html(text, &formatting), &enclosure))
        };
        let said = taken_up(&filed, &HashSet::new());
        assert_eq!(said.text, text);
        assert_eq!(said.formatting, formatting);
        assert_eq!(said.pictures, [picture("ore_1_d1")]);
        let read = said.enclosure.expect("enclosed");
        assert_eq!((read.kind, &read.head, &read.html), (kind, &enclosure.head, &enclosure.html));
        assert_eq!(read.said.trim(), "Lunch?");
        assert_eq!(read.images, enclosure.images);
        assert!(!said.is_reduced);
    }
}

#[test]
fn a_draft_filed_by_ore_keeps_the_spaces_its_lines_start_and_end_with() {
    for text in ["Hello,\n\n-- \nAnan\nBangkok", "so   \n  - this "] {
        let filed = body(&formatted::html(text, &Formatting::default()));
        assert_eq!(taken_up(&filed, &HashSet::new()).text, text);
    }
}

#[test]
fn a_reply_begun_in_apple_mail_or_thunderbird_keeps_its_quote() {
    for html in [
        r#"<html><head></head><body style="overflow-wrap: break-word;">Friday works.<br id="lineBreakAtBeginningOfMessage"><div><br><blockquote type="cite"><div>On 7 Dec 2026, at 10:00, Ploy &lt;ploy@ore.example&gt; wrote:</div><br class="Apple-interchange-newline"><div><div>Hi Nok:</div><div>Lunch?</div></div></blockquote></div><br></body></html>"#,
        r#"<div dir="ltr">Friday works.</div><div dir="ltr"><br><blockquote type="cite">On 7 Dec 2026, at 10:00, Ploy &lt;ploy@ore.example&gt; wrote:<br><br></blockquote></div><blockquote type="cite"><div dir="ltr">Hi Nok:<br>Lunch?</div></blockquote>"#,
        r#"<p>Friday works.</p><div class="moz-cite-prefix">On 7 Dec 2026, at 10:00, Ploy &lt;ploy@ore.example&gt; wrote:<br></div><blockquote type="cite" cite="mid:x@ore.example"><p>Hi Nok:</p><p>Lunch?</p></blockquote><div class="moz-signature">Nok</div>"#,
    ] {
        let said = taken(html);
        assert_eq!(said.text.lines().next(), Some("Friday works."), "{}", said.text);
        assert!(!said.text.contains("Lunch"), "{}", said.text);
        let quote = said.enclosure.unwrap_or_else(|| panic!("a quote in {html}"));
        assert_eq!(quote.head, "On 7 Dec 2026, at 10:00, Ploy <ploy@ore.example> wrote:");
        assert!(quote.said.contains("Hi Nok:") && quote.said.contains("Lunch?"), "{}", quote.said);
        assert!(!quote.said.contains("wrote:"), "{}", quote.said);
    }
}

#[test]
fn an_answer_begun_in_outlook_keeps_what_is_under_its_header() {
    let said = taken(
        r#"<html><head><style type="text/css" style="display:none;"> P {margin-top:0;margin-bottom:0;} </style></head><body dir="ltr">
        <div class="elementToProof" style="font-family: Aptos; font-size: 12pt; color: rgb(0, 0, 0);">Friday works.</div>
        <div class="elementToProof" style="font-family: Aptos; font-size: 12pt; color: rgb(0, 0, 0);"><br></div>
        <div id="appendonsend"></div><hr style="display:inline-block;width:98%" tabindex="-1">
        <div id="divRplyFwdMsg" dir="ltr"><font face="Calibri"><b>From:</b> Ploy &lt;ploy@ore.example&gt;<br><b>Sent:</b> Monday<br><b>Subject:</b> Lunch</font><div>&nbsp;</div></div>
        <p>Lunch?</p><p>On Friday</p></body></html>"#,
    );
    assert_eq!((said.text.as_str(), said.is_reduced), ("Friday works.", false), "one font, in black, is Outlook's own");
    assert_eq!(said.formatting, Formatting::default());
    let quote = said.enclosure.expect("the conversation");
    assert_eq!(quote.head, "From: Ploy <ploy@ore.example>\nSent: Monday\nSubject: Lunch");
    assert!(quote.html.is_some_and(|html| html.contains("Lunch?") && html.contains("On Friday")));
}

#[test]
fn what_the_person_wrote_in_or_under_what_they_quote_stays_theirs() {
    let attribution = r#"<div class="gmail_attr">On Mon, Ploy wrote:<br></div>"#;
    for (html, text) in [
        (
            format!(
                r#"<div class="gmail_quote">{attribution}<blockquote class="gmail_quote">Lunch?</blockquote></div><div>Yes!</div>"#
            ),
            "On Mon, Ploy wrote:\nLunch?\nYes!",
        ),
        (
            format!(
                r#"<div class="gmail_quote">{attribution}<blockquote class="gmail_quote">Lunch?</blockquote><div>Yes!</div><blockquote class="gmail_quote">Where?<blockquote>Soi 4</blockquote></blockquote></div>"#
            ),
            "On Mon, Ploy wrote:\nLunch?\nYes!\nWhere?\n> Soi 4",
        ),
        (r#"<div>Mark:</div><blockquote type="cite">Well said</blockquote>"#.to_owned(), "Mark:\nWell said"),
    ] {
        let said = taken(&html);
        assert_eq!(said.enclosure, None, "{html}");
        assert_eq!(said.text, text);
        assert!(said.formatting.lines.contains(&Line::Quote), "{html}");
    }
}

#[test]
fn a_signature_under_the_quote_stays_with_the_persons_words() {
    let said = taken(
        r#"<div dir="ltr">Yes!</div><br><div class="gmail_quote"><div class="gmail_attr">On Mon, Ploy wrote:<br></div><blockquote class="gmail_quote">Lunch?</blockquote></div><br clear="all"><div><br></div><span class="gmail_signature_prefix">-- </span><br><div dir="ltr" class="gmail_signature"><div dir="ltr">Nok</div></div>"#,
    );
    assert!(said.enclosure.is_some());
    assert!(said.text.starts_with("Yes!\n") && said.text.ends_with("--\nNok"), "{:?}", said.text);
}

#[test]
fn pictures_stay_among_the_words_and_those_not_there_are_named() {
    let html = r#"<div>Here: <img src="cid:Map@x" alt="map" width="240"> and <img src="https://web.example/logo.png" alt="logo"> <img src="https://web.example/1f600.png" alt="😀"></div>"#;
    let said = taken_up(&Body { images: vec![picture("map@x")], ..body(html) }, &HashSet::new());
    assert_eq!(said.text, "Here: [image: map] and [image: logo] 😀");
    assert_eq!(
        marked(&said.text, &said.formatting),
        [("[image: map]", &Mark::Picture { id: "map@x".to_owned(), width: Some(240) })]
    );
    assert_eq!(said.pictures, [picture("map@x")]);
    assert!(said.is_reduced, "the one on the web is only named");

    let placed = format!(r#"<div>Hi</div><img src="cid:map@x" style="{}">"#, crate::layout::PLACED);
    let files = HashSet::from(["map@x".to_owned()]);
    let said = taken_up(&Body { images: vec![picture("map@x")], ..body(&placed) }, &files);
    assert_eq!((said.text.as_str(), said.pictures.len()), ("Hi", 0), "a file of the draft goes as a file");
}

#[test]
fn no_word_is_lost_and_what_is_said_to_be_gone_is() {
    for (html, text) in [
        ("<table><tr><td>Tea</td><td>40</td></tr><tr><td></td><td>60</td></tr></table>", "Tea\t40\n\t60"),
        ("<h2>Plan</h2><p>One</p><p>Two</p>", "Plan\n\nOne\n\nTwo"),
        ("<pre>a  b\nc</pre>", "a  b\nc"),
        (r#"<p>One <span style="font-size:24px">big</span></p>"#, "One big"),
        (r#"<p>One <span style="background-color:#ff0">note</span></p>"#, "One note"),
        (r#"<p style="text-align:center">Mid</p>"#, "Mid"),
        (r#"<ol start="4"><li>four</li></ol>"#, "four"),
        (r#"<div>x<hr>y</div>"#, "x\ny"),
    ] {
        let said = taken(html);
        assert_eq!((said.text.as_str(), said.is_reduced), (text, true), "{html}");
    }
    for (html, text) in [
        ("<p>One</p><p>Two</p>", "One\n\nTwo"),
        ("<p>To do:</p><ul><li>one<ul><li>two</li></ul></li></ul><p>Done</p>", "To do:\none\ntwo\nDone"),
        (r#"<div style="font-family:verdana;font-size:large">All alike</div>"#, "All alike"),
    ] {
        let said = taken(html);
        assert_eq!((said.text.as_str(), said.is_reduced), (text, false), "{html}");
    }
}

#[test]
fn a_draft_with_no_page_to_read_goes_by_its_text() {
    let plain = Body { text: Some("Hi\r\n> quoted\r\n".to_owned()), ..Body::default() };
    let said = taken_up(&plain, &HashSet::new());
    assert_eq!((said.text.as_str(), said.is_reduced), ("Hi\n> quoted", false));

    let deep = format!("{}Hello{}", "<div>".repeat(600), "</div>".repeat(600));
    let said = taken(&deep);
    assert_eq!((said.text.as_str(), said.is_reduced), ("Hello", true));
}
