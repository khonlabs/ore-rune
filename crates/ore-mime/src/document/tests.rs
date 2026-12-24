//! Mail HTML as the reader shows it, its document written as an [`outline`].

mod boxes;
mod lines;
mod lists;
pub(super) mod outline;
mod page;
mod pictures;
mod placing;
mod tables;
mod text;

use ore_core::document::{
    Block, Case, Color, ColorScheme, Href, ImageSource, Length, LineHeight, Margin, Px, READING, SourceId, Window,
};
use ore_core::{Body, InlineImage};

use super::*;
use outline::outline;

#[test]
fn quotes_nest() {
    assert_eq!(
        outline("<p>Reply</p><blockquote>Earlier<blockquote>First</blockquote>again</blockquote>"),
        "p: Reply\n¶\nquote{margin 0 40 0 40}\n  p: Earlier\n  ¶\n  quote{margin 0 40 0 40}\n    p: First\n  ¶\n  p: again"
    );
    let deep = "<blockquote>".repeat(40) + "deep";
    let document = from_html(&deep);
    let mut depth = 0;
    let mut blocks = &document.blocks;
    while let Some(inner) = blocks.iter().find_map(|block| match block {
        Block::Quote(inner) => Some(inner),
        _ => None,
    }) {
        depth += 1;
        blocks = &inner.blocks;
    }
    assert_eq!(depth, MAX_NESTING);
}

#[test]
fn the_history_a_reply_quotes_is_found_however_its_mail_program_draws_it() {
    // Gmail draws the line beside its quote with the quote's own styles.
    let gmail = r#"<div dir="ltr"><div>Thank you so much.</div><div><br></div><div>Best regards,</div><div>Nok</div></div><br>
<div class="gmail_quote gmail_quote_container"><div dir="ltr" class="gmail_attr">ในวันที่ อังคาร 8 ธ.ค. 2026 เวลา 17:16 น. Ploy &lt;<a href="mailto:ploy@ore.example">ploy@ore.example</a>&gt; เขียนว่า:<br></div>
<blockquote class="gmail_quote" style="margin:0px 0px 0px 0.8ex;border-left:1px solid rgb(204,204,204);padding-left:1ex"><div dir="ltr">Welcome aboard!</div></blockquote></div>"#;
    // Outlook draws the line over its header with a box's top edge.
    let outlook = r#"<div class="WordSection1"><p class="MsoNormal">Thanks, see you then.</p><p class="MsoNormal">&nbsp;</p>
<div style="border:none;border-top:solid #E1E1E1 1.0pt;padding:3.0pt 0in 0in 0in"><p class="MsoNormal"><b>From:</b> Ploy &lt;ploy@ore.example&gt;<br><b>Sent:</b> Monday, December 7, 2026 9:00 AM<br><b>To:</b> Nok<br><b>Subject:</b> Lunch</p></div>
<p class="MsoNormal">&nbsp;</p><p class="MsoNormal">Shall we meet?</p></div>"#;
    for (html, says) in [(gmail, "Thank you so much.⏎⏎Best regards,⏎Nok"), (outlook, "Thanks, see you then.")] {
        let document = from_html(html);
        let fresh = ore_core::document::fresh(&document);
        let said: Vec<String> =
            fresh.blocks().filter_map(|block| Some(block.text()?.content().replace('\n', "⏎"))).collect();
        assert_eq!(said, [says]);
        assert!(fresh.is_trimmed());
    }
}

#[test]
fn a_quote_is_drawn_as_its_page_draws_it() {
    // Gmail, and Yahoo after it, draw the line beside a quote with the quote's own styles. The room
    // the page sets above and below it stays: none in Gmail's, a browser's in Yahoo's.
    let gmail = "margin:0px 0px 0px 0.8ex;border-left:1px solid rgb(204,204,204);padding-left:1ex";
    let yahoo = "border-left: 2px solid rgb(16, 16, 255); margin-left: 5px; padding-left: 5px;";
    for (line, look, room) in [
        (gmail, "quote{border 0 0 0 1 #cccccc, pad 0 0 0 7, margin 0 0 0 5.59375}", ""),
        (yahoo, "quote{border 0 0 0 2 #1010ff, pad 0 0 0 5, margin 0 40 0 5}", "\n  ¶"),
    ] {
        let html = format!(
            "<p>Reply</p><blockquote style=\"{line}\"><div>Earlier</div>\
             <blockquote style=\"{line}\">First</blockquote></blockquote><p>Thanks</p>"
        );
        assert_eq!(
            outline(&html),
            format!("p: Reply\n¶\n{look}\n  p: Earlier{room}\n  {look}\n    p: First\n¶\np: Thanks"),
            "{line}"
        );
        // Its line's colour isn't one the page sets for its words: it reads on the window's own page.
        assert_eq!(from_html(&html).color_scheme(), None, "{line}");
    }
    for (style, drawn) in [
        (
            "background:#f4f4f4;border-left:4px solid #cccccc;padding:8px 12px;margin:0",
            "quote{fill #f4f4f4, border 0 0 0 4 #cccccc, pad 8 12 8 12}\n  p: Earlier",
        ),
        (
            "border-left:2px solid #ccc;border-radius:4px",
            "quote{border 0 0 0 2 #cccccc, radius 4, margin 0 40 0 40}\n  p: Earlier",
        ),
        (
            "margin:1em auto;max-width:400px;text-align:center",
            "quote{align center, margin 0 auto 0 auto, max 400}\n  p: Earlier",
        ),
        // What an editor's indent button writes is no quote.
        ("margin:0 0 0 40px;border:none;padding:0px", "box{margin 0 0 0 40}\n  p: Earlier"),
        // One its page says nothing of is set in as browsers set it.
        ("", "quote{margin 0 40 0 40}\n  p: Earlier"),
    ] {
        assert_eq!(outline(&format!("<blockquote style=\"{style}\">Earlier</blockquote>")), drawn, "{style}");
    }
}

#[test]
fn hidden_text_stays_hidden() {
    let preheader = "<div style=\"display:none;max-height:0;overflow:hidden\">Preview line&zwnj;&nbsp;</div>";
    assert_eq!(outline(&format!("{preheader}<p>Body</p>")), "p: Body");
    for hidden in [
        "<span hidden>x</span>",
        "<span style=\"visibility: hidden\">x</span>",
        "<span style=\"opacity:0\">x</span>",
        "<div style=\"DISPLAY: NONE !important\">x</div>",
        "<div style=\"height:0;overflow:hidden\">x</div>",
    ] {
        assert_eq!(outline(&format!("{hidden}Shown")), "p: Shown", "{hidden}");
    }
    // Everything inside goes with it, until its own end tag.
    assert_eq!(outline("<div style=\"display:none\"><div>a</div><p>b</p>c</div>Shown"), "p: Shown");
    // A hidden paragraph ends where a browser ends it: at the next block.
    assert_eq!(outline("<p style=\"display:none\">hidden<p>Shown"), "p: Shown");
}

#[test]
fn what_never_shows_is_dropped() {
    assert_eq!(
        outline(
            "<html><head><title>T</title><style>p{color:red}</style><meta charset=utf-8></head>\
             <body><script>alert(1)</script><p>Text</p><svg><text>drawn</text></svg>\
             <video><p>fallback</p></video><select><option>o</select><!-- comment --></body></html>"
        ),
        "p: Text"
    );
    assert_eq!(
        outline("<form><input value=\"x\"><button>Send</button></form>"),
        "p: [box{align center, fill #efefef, border 2 2 2 2 #767676, pad 1 6 1 6}(p: Send)]"
    );
}

#[test]
fn a_page_of_several_parts_reads_as_one() {
    let joined = "<html><head><style>p{}</style></head><body><p>First part</p></body></html>\
                  <div style=\"white-space: pre-wrap\">Plain part</div>\
                  <!DOCTYPE html><html><body><p>Second page</p></body></html>";
    assert_eq!(outline(joined), "p: First part\n¶\np: Plain part\n¶\np: Second page");
}

#[test]
fn broken_markup_reads_as_a_browser_reads_it() {
    assert_eq!(outline("<b>unclosed <i>tags"), "p: **unclosed ****_tags_**");
    assert_eq!(outline("stray</b></div></blockquote> end"), "p: stray end");
    assert_eq!(outline("a</br>b"), "p: a⏎b");
    assert_eq!(outline("a < b and c > d"), "p: a < b and c > d");
    // An unclosed comment, or tag, runs to the end.
    assert_eq!(outline("shown<!-- never closed <p>hidden</p>"), "p: shown");
    assert_eq!(outline("shown<a href=\"https://x.example>hidden"), "p: shown");
}

#[test]
fn a_body_shows_its_html_else_its_text() {
    let html = Body { html: Some("<p>Page</p>".into()), text: Some("Text".into()), ..Body::default() };
    assert_eq!(of_body(&html), from_html("<p>Page</p>"));
    assert_eq!(of_body(&Body::text("Text")), from_text("Text"));
    let plain_only = Body { plain: "Words".into(), ..Body::default() };
    assert_eq!(of_body(&plain_only), from_text("Words"));
    let image = InlineImage { content_id: "a".into(), mime_type: "image/png".into(), data: vec![1].into() };
    assert_eq!(Body { images: vec![image.clone()], ..Body::default() }.image("a"), Some(&image));
}

#[test]
fn the_pages_sheets_style_it_as_its_attributes_do() {
    let document = from_html(
        "<style>.stat { font-size: 32px; line-height: 40px; color: #1a73e8 } td.label { color: #5f6368 } \
         #total { font-weight: bold }</style>\
         <div class=\"stat\" id=\"total\">1.2K</div><table><tr><td class=\"label\">Clicks</td></tr></table>",
    );
    let Some(Block::Paragraph(stat)) = document.blocks.first() else { panic!("a paragraph: {:?}", document.blocks) };
    let style = stat.styles()[0].style;
    assert_eq!(style.size, Some(Px::new(32.0)));
    assert_eq!(style.line, Some(LineHeight::Px(Px::new(40.0))));
    assert_eq!((style.color, style.is_bold()), (Some(Color::rgb(26, 115, 232)), true));
    assert_eq!(document.color_scheme(), Some(ColorScheme::Light), "drawn on the light page it set its colours for");
    // A size relative to one the page never set is a share of the size the person reads at.
    let Some(Block::Paragraph(small)) = from_html("<small>fine print</small>").blocks.first().cloned() else {
        panic!("a paragraph")
    };
    assert!(small.styles()[0].style.size.is_some_and(|size| size < Px::new(READING)));
}

/// A page is kept as long as the message is in the reader.
#[test]
fn a_page_keeps_no_room_for_what_never_comes() {
    let page = "<div style=\"border: 1px solid\"><p>One</p><p>Two</p></div><table><tr><td>A cell</td></tr></table>";
    let document = from_html(page);
    let [Block::Frame(frame), Block::Table(table)] = &document.blocks[..] else { panic!("{:?}", document.blocks) };
    assert_eq!(frame.blocks.capacity(), frame.blocks.len());
    assert_eq!(table.rows[0].capacity(), 1);
}

/// Crafted pages that would take quadratic time in a careless reader: each must finish at once.
#[test]
fn hostile_pages_are_read_in_linear_time() {
    let pages = [
        "<div>".repeat(200_000),
        "<blockquote>".repeat(200_000),
        "<table><tr><td>".repeat(100_000),
        "</x>".repeat(250_000),
        "<li>x".repeat(200_000),
        "<table>".to_owned() + &"<td>x".repeat(200_000),
        "<a href=\"https://x.example\">x".repeat(50_000),
        "<b>".repeat(100_000) + &"<p>x".repeat(100_000),
        "<span style=\"display:none\">".repeat(100_000) + "x",
        "<p>".to_owned() + &"x<br>".repeat(200_000),
        "<!--".to_owned() + &"x".repeat(1_000_000),
        "<a title=\"".to_owned() + &"x".repeat(1_000_000),
        "https://x.example/".to_owned() + &")".repeat(500_000),
        "<img src=\"cid:a\">".repeat(60_000),
        "<ul>".repeat(200_000),
        "<style>.a .b .c .d { color: red } div div div div div div div x { color: blue } * { margin: 0 }</style>"
            .to_owned()
            + &"<div class=\"a b c\">".repeat(100_000),
        format!("<style>{}</style>", ".a .a .a .a .a .a .a .z { color: red } ".repeat(5_000))
            + &"<div class=\"a\">x".repeat(20_000),
        "<div style=\"display:flex\">".repeat(100_000),
        "<span style=\"display:inline-block\">".repeat(100_000),
        "<html a>".to_owned() + &(0..100_000).map(|n| format!("<html a{n}>")).collect::<String>(),
        // Custom properties, each naming the next twenty times over, the last naming none there is.
        "<p style=\"color: var(--p0)".to_owned()
            + &(0..8).map(|n| format!("; --p{n}: {}", format!("var(--p{}, )", n + 1).repeat(20))).collect::<String>()
            + "\">x",
        format!("<body style=\"--long: {}\">", "x ".repeat(200_000))
            + &"<p style=\"margin: var(--long)\">x".repeat(10_000),
        "<body style=\"".to_owned()
            + &(0..20_000).map(|n| format!("--p{n}: 1; ")).collect::<String>()
            + "\">"
            + &"<p style=\"--own: 1\">x".repeat(10_000),
    ];
    for page in pages {
        let document = from_html(&page);
        assert!(document.blocks.len() <= page.len());
    }
}
