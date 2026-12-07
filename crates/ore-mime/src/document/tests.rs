//! Mail HTML as the reader shows it. Each test writes the document as an outline: a block a line,
//! nested blocks indented, emphasis as `**bold**`, `_italic_`, `__underline__`, `~~strike~~` and
//! `` `code` ``, and links as `[text](href)`.

use ore_core::Document;
use ore_core::document::{Block, Image, ImageSource, ListKind, SourceId, Style, Text};
use ore_core::{Body, InlineImage};

use super::*;

fn outline(html: &str) -> String {
    let document = from_html(html);
    let mut lines = Vec::new();
    write_blocks(&document, &document.blocks, 0, &mut lines);
    lines.join("\n")
}

fn write_blocks(document: &Document, blocks: &[Block], depth: usize, lines: &mut Vec<String>) {
    let indent = "  ".repeat(depth);
    for block in blocks {
        match block {
            Block::Paragraph(text) => lines.push(format!("{indent}p: {}", inline(text))),
            Block::Heading(heading) => lines.push(format!("{indent}h{}: {}", heading.level, inline(&heading.text))),
            Block::Preformatted(text) => lines.push(format!("{indent}pre: {}", inline(text))),
            Block::Rule => lines.push(format!("{indent}rule")),
            Block::Quote(inner) => {
                lines.push(format!("{indent}quote"));
                write_blocks(document, inner, depth + 1, lines);
            }
            Block::List(list) => {
                lines.push(match list.kind {
                    ListKind::Bullets => format!("{indent}bullets"),
                    ListKind::Numbers { start } => format!("{indent}numbers from {start}"),
                });
                for item in &list.items {
                    lines.push(format!("{indent}  item"));
                    write_blocks(document, item, depth + 2, lines);
                }
            }
            Block::Table(table) => {
                lines.push(format!("{indent}table of {}", table.columns()));
                for row in &table.rows {
                    let cells: Vec<String> = row
                        .iter()
                        .map(|cell| {
                            let mut inner = Vec::new();
                            write_blocks(document, &cell.blocks, 0, &mut inner);
                            let mark = if cell.header { "th" } else { "td" };
                            let span = if cell.span > 1 { format!("*{}", cell.span) } else { String::new() };
                            format!("{mark}{span}({})", inner.join("; "))
                        })
                        .collect();
                    lines.push(format!("{indent}  {}", cells.join(" | ")));
                }
            }
            Block::Images(images) => {
                let images: Vec<String> = images.iter().map(|image| describe(document, image)).collect();
                lines.push(format!("{indent}images: {}", images.join(", ")));
            }
        }
    }
}

fn describe(document: &Document, image: &Image) -> String {
    let mut description = match document.source(image.source) {
        Some(ImageSource::Attached(id)) => format!("cid:{id}"),
        Some(ImageSource::Embedded { mime_type, data }) => format!("{mime_type} of {} bytes", data.len()),
        Some(ImageSource::Remote(href)) => href.to_string(),
        None => "no source".to_owned(),
    };
    if !image.alt.is_empty() {
        description.push_str(&format!(" \"{}\"", image.alt));
    }
    if let (Some(w), Some(h)) = (image.width, image.height) {
        description.push_str(&format!(" {w}x{h}"));
    }
    if let Some(link) = &image.link {
        description.push_str(&format!(" -> {link}"));
    }
    description
}

/// The text with its styles and links marked.
fn inline(text: &Text) -> String {
    let content = text.content();
    // (position, closes, marker): at one position, closing marks come before opening ones.
    let mut marks: Vec<(usize, bool, String)> = Vec::new();
    for styled in text.styles() {
        let marker = markers(styled.style);
        marks.push((styled.range.start, false, marker.clone()));
        marks.push((styled.range.end, true, marker.chars().rev().collect()));
    }
    for link in text.links() {
        marks.push((link.range.start, false, "[".into()));
        marks.push((link.range.end, true, format!("]({})", link.href)));
    }
    marks.sort_by_key(|(position, closes, _)| (*position, !*closes));
    let mut out = String::new();
    let mut copied = 0;
    for (position, _, marker) in marks {
        out.push_str(&content[copied..position]);
        out.push_str(&marker);
        copied = position;
    }
    out.push_str(&content[copied..]);
    out.replace('\n', "⏎")
}

fn markers(style: Style) -> String {
    [(style.bold, "**"), (style.italic, "_"), (style.underline, "__"), (style.strike, "~~"), (style.code, "`")]
        .into_iter()
        .filter(|(on, _)| *on)
        .map(|(_, marker)| marker)
        .collect()
}

#[test]
fn paragraphs_stand_apart_and_divs_sit_on_lines() {
    assert_eq!(outline("<p>One</p><p>Two</p>"), "p: One\np: Two");
    assert_eq!(outline("<div>Line 1</div><div>Line 2</div>"), "p: Line 1⏎Line 2");
    // An empty line written as a `div` holding a `br` (Gmail, Apple Mail) stays an empty line.
    assert_eq!(outline("<div>a</div><div><br></div><div>b</div>"), "p: a⏎⏎b");
    // A `br` at the end of a block adds no line of its own.
    assert_eq!(outline("<div>a<br></div><div>b</div>"), "p: a⏎b");
    assert_eq!(outline("one<br>two<br><br>three"), "p: one⏎two⏎⏎three");
    assert_eq!(outline("Before<p>Inside</p>After"), "p: Before\np: Inside\np: After");
}

#[test]
fn whitespace_reads_as_one_space() {
    assert_eq!(outline("  Hello \n\t  world  "), "p: Hello world");
    assert_eq!(outline("<p>\n  Hello\n</p>"), "p: Hello");
    // A no-break space is kept; a paragraph of nothing but spaces and invisible padding is dropped.
    assert_eq!(outline("a&nbsp;&nbsp;b<p>&nbsp;&zwnj;&#847;&#8203;</p>"), "p: a\u{a0}\u{a0}b");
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
        "p: [one](https://a.example) [two](https://b.example)"
    );
}

#[test]
fn a_link_around_blocks_links_each_of_them() {
    assert_eq!(
        outline("<a href=\"https://x.example\"><p>Title</p><p>Summary</p></a>"),
        "p: [Title](https://x.example)\np: [Summary](https://x.example)"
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
    assert_eq!(outline("<h1>Big</h1><h3>Small <b>bold</b></h3>text"), "h1: Big\nh3: Small **bold**\np: text");
    // The line break right after `<pre>` is not part of its text; the rest is kept as written.
    assert_eq!(outline("<pre>\n  a  b\r\n\tc\n</pre>"), "pre:   a  b⏎\tc");
    assert_eq!(outline("<div style=\"white-space: pre-wrap\">one  two\r\nthree</div>"), "p: one  two⏎three");
}

#[test]
fn lists_number_and_nest() {
    assert_eq!(
        outline("<ul><li>One</li><li>Two<ol start=\"3\"><li>Three</li></ol></li><li></li></ul>"),
        "bullets\n  item\n    p: One\n  item\n    p: Two\n    numbers from 3\n      item\n        p: Three"
    );
    // Items without end tags end where the next starts.
    assert_eq!(outline("<ol><li>a<li>b</ol>"), "numbers from 1\n  item\n    p: a\n  item\n    p: b");
    // An item outside a list is a line.
    assert_eq!(outline("<li>a</li><li>b</li>"), "p: a⏎b");
}

#[test]
fn quotes_nest() {
    assert_eq!(
        outline("<p>Reply</p><blockquote>Earlier<blockquote>First</blockquote>again</blockquote>"),
        "p: Reply\nquote\n  p: Earlier\n  quote\n    p: First\n  p: again"
    );
    let deep = "<blockquote>".repeat(40) + "deep";
    let document = from_html(&deep);
    let mut depth = 0;
    let mut blocks = &document.blocks;
    while let [Block::Quote(inner)] = blocks.as_slice() {
        depth += 1;
        blocks = inner;
    }
    assert_eq!(depth, MAX_NESTING);
}

#[test]
fn hidden_text_stays_hidden() {
    let preheader = "<div style=\"display:none;max-height:0;overflow:hidden\">Preview line&zwnj;&nbsp;</div>";
    assert_eq!(outline(&format!("{preheader}<p>Body</p>")), "p: Body");
    for hidden in [
        "<span hidden>x</span>",
        "<span style=\"visibility: hidden\">x</span>",
        "<span style=\"mso-hide: all\">x</span>",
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
    assert_eq!(outline("<form><input value=\"x\"><button>Send</button></form>"), "p: Send");
}

#[test]
fn layout_tables_read_cell_by_cell() {
    assert_eq!(outline("<table><tr><td><p>One</p><p>Two</p></td></tr></table>"), "p: One\np: Two");
    assert_eq!(
        outline("<table><tr><td><img src=\"cid:a\"></td><td><h2>News</h2><p>Story</p></td></tr></table>"),
        "images: cid:a\nh2: News\np: Story"
    );
    // A table holding a table lays the page out.
    assert_eq!(outline("<table><tr><td>a</td><td><table><tr><td>b</td></tr></table></td></tr></table>"), "p: a\np: b");
}

#[test]
fn tables_of_data_stay_tables() {
    assert_eq!(
        outline("<table><tr><th>Item</th><th>Price</th></tr><tr><td>Tea</td><td><b>50</b></td></tr></table>"),
        "table of 2\n  th(p: Item) | th(p: Price)\n  td(p: Tea) | td(p: **50**)"
    );
    // Without headers, a cell of text in every place.
    assert_eq!(
        outline("<table><tr><td>a</td><td>b</td></tr><tr><td colspan=2>wide</td></tr></table>"),
        "table of 2\n  td(p: a) | td(p: b)\n  td*2(p: wide)"
    );
    // Cells and rows end where the next starts; a caption shows above.
    assert_eq!(
        outline("<table><caption>Totals</caption><tr><th>A<th>B<tr><td>1<td>2</table>"),
        "p: Totals\ntable of 2\n  th(p: A) | th(p: B)\n  td(p: 1) | td(p: 2)"
    );
    // A data table inside a layout table is kept.
    assert_eq!(
        outline("<table><tr><td><table><tr><th>k</th><th>v</th></tr></table></td></tr></table>"),
        "table of 2\n  th(p: k) | th(p: v)"
    );
    // Too wide to read as a table.
    let wide = format!("<table><tr>{}</tr></table>", "<th>x</th>".repeat(MAX_COLUMNS + 1));
    assert!(!outline(&wide).starts_with("table"));
}

#[test]
fn pictures_come_from_the_message_its_page_or_the_web() {
    assert_eq!(
        outline(
            "<img src=\"cid:Logo%40Example.COM\" alt=\" The\nlogo \"><img src=\"data:image/png;base64,iVBORw0KGgo=\">\
             <img src=\"http://x.example/a.png\" width=\"600\" height=\"200\">"
        ),
        "images: cid:logo@example.com \"The logo\", image/png of 8 bytes, https://x.example/a.png 600x200"
    );
    for dropped in [
        "<img src=\"/relative.png\">",
        "<img src=\"file:///etc/passwd\">",
        "<img src=\"data:text/html,<script>\">",
        "<img src=\"javascript:x\">",
        "<img>",
        // Tracking pixels and spacers.
        "<img src=\"https://t.example/o.gif\" width=\"1\" height=\"1\">",
        "<img src=\"https://t.example/o.gif\" style=\"width:0;height:0\">",
        "<img src=\"https://t.example/spacer.gif\" width=\"20\" height=\"1\">",
        "<img src=\"https://t.example/o.gif\" style=\"display:none\">",
    ] {
        assert_eq!(outline(dropped), "", "{dropped}");
    }
}

#[test]
fn pictures_side_by_side_share_a_row() {
    assert_eq!(outline("<img src=\"cid:a\"> <img src=\"cid:b\">"), "images: cid:a, cid:b");
    assert_eq!(outline("<img src=\"cid:a\"><br><img src=\"cid:b\">"), "images: cid:a\nimages: cid:b");
    assert_eq!(outline("<div><img src=\"cid:a\"></div><div><img src=\"cid:b\"></div>"), "images: cid:a\nimages: cid:b");
    assert_eq!(outline("Text <img src=\"cid:a\"> more"), "p: Text\nimages: cid:a\np: more");
    assert_eq!(outline("<a href=\"https://x.example\"><img src=\"cid:a\"></a>"), "images: cid:a -> https://x.example");
}

#[test]
fn a_picture_shown_twice_loads_once() {
    let document = from_html("<img src=\"cid:a\"><p>x</p><img src=\"CID:A\" alt=\"again\"><img src=\"cid:b\">");
    assert_eq!(document.sources(), [ImageSource::Attached("a".into()), ImageSource::Attached("b".into())]);
    let ids: Vec<SourceId> = document.images().iter().map(|image| image.source).collect();
    assert_eq!(ids, [SourceId(0), SourceId(0), SourceId(1)]);
}

#[test]
fn pictures_from_too_many_sources_are_left_out() {
    let html: String = (0..MAX_IMAGES + 10).map(|n| format!("<img src=\"cid:{n}\">")).collect();
    let document = from_html(&(html + "<img src=\"cid:0\">"));
    assert_eq!(document.sources().len(), MAX_IMAGES);
    assert_eq!(document.images().len(), MAX_IMAGES + 1, "a source already loaded still shows");
}

#[test]
fn outlook_paragraphs_sit_on_lines() {
    assert_eq!(
        outline(
            "<p class=MsoNormal>Hi Ploy,<o:p></o:p></p><p class=MsoNormal><o:p>&nbsp;</o:p></p>\
             <p class=MsoNormal>Thanks<o:p></o:p></p>"
        ),
        "p: Hi Ploy,⏎\u{a0}⏎Thanks"
    );
    assert_eq!(outline("<p style=\"margin:0\">a</p><p style=\"margin: 0 0 0 0\">b</p>"), "p: a⏎b");
}

#[test]
fn a_page_of_several_parts_reads_as_one() {
    let joined = "<html><head><style>p{}</style></head><body><p>First part</p></body></html>\
                  <div style=\"white-space: pre-wrap\">Plain part</div>\
                  <!DOCTYPE html><html><body><p>Second page</p></body></html>";
    assert_eq!(outline(joined), "p: First part\np: Plain part\np: Second page");
}

#[test]
fn broken_markup_reads_as_a_browser_reads_it() {
    assert_eq!(outline("<b>unclosed <i>tags"), "p: **unclosed** **_tags_**");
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
    ];
    for page in pages {
        let document = from_html(&page);
        assert!(document.blocks.len() <= page.len());
    }
}
