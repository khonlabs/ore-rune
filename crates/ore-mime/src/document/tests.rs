//! Mail HTML as the reader shows it. Each test writes the document as an outline: a block a line,
//! nested blocks indented, emphasis as `**bold**`, `_italic_`, `__underline__`, `~~strike~~` and
//! `` `code` ``, and links as `[text](href)`. A box's look follows its name in braces, a
//! paragraph's room is `¶` and room the page set `space <px>`.

use ore_core::Document;
use ore_core::document::{
    Atom, Block, Color, ColorScheme, Cross, Frame, Href, Image, ImageSource, Justify, Length, LineHeight, ListKind,
    Look, Margin, Px, Side, SourceId, Space, Style, Text, TextSize,
};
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
            Block::Space(space) => lines.push(format!("{indent}{}", room(*space))),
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
                lines.push(format!("{indent}table of {}{}", table.columns(), look(&table.look)));
                for row in &table.rows {
                    let cells: Vec<String> = row
                        .iter()
                        .map(|cell| {
                            let mut inner = Vec::new();
                            write_blocks(document, &cell.blocks, 0, &mut inner);
                            let mark = if cell.header { "th" } else { "td" };
                            let span = if cell.span > 1 { format!("*{}", cell.span) } else { String::new() };
                            let rows = if cell.rows > 1 { format!("^{}", cell.rows) } else { String::new() };
                            format!("{mark}{span}{rows}{}({})", look(&cell.look), inner.join("; "))
                        })
                        .collect();
                    lines.push(format!("{indent}  {}", cells.join(" | ")));
                }
            }
            Block::Image(image) => lines.push(format!("{indent}image: {}", describe(document, image))),
            Block::Inline(atoms) => {
                let atoms: Vec<String> = atoms
                    .iter()
                    .map(|atom| match atom {
                        Atom::Image(image) => describe(document, image),
                        Atom::Frame(frame) => {
                            let mut inner = Vec::new();
                            write_blocks(document, &frame.blocks, 0, &mut inner);
                            format!("box{}({})", look(&frame.look), inner.join("; "))
                        }
                    })
                    .collect();
                lines.push(format!("{indent}line: {}", atoms.join(", ")));
            }
            Block::Frame(frame) => {
                let link = frame.link.as_ref().map(|link| format!(" -> {link}")).unwrap_or_default();
                lines.push(format!("{indent}box{}{link}", look(&frame.look)));
                write_blocks(document, &frame.blocks, depth + 1, lines);
            }
            Block::Row(row) => {
                let mut setting = Vec::new();
                if row.justify != Justify::default() {
                    setting.push(format!("{:?}", row.justify).to_lowercase());
                }
                if row.cross != Cross::default() {
                    setting.push(format!("cross {:?}", row.cross).to_lowercase());
                }
                if !row.gap.is_zero() {
                    setting.push(format!("gap {}", row.gap.get()));
                }
                if row.wrap {
                    setting.push("wrap".to_owned());
                }
                let setting = if setting.is_empty() { String::new() } else { format!(" [{}]", setting.join(", ")) };
                lines.push(format!("{indent}row{}{setting}", look(&row.look)));
                for item in &row.items {
                    write_item(document, item, depth + 1, lines);
                }
            }
        }
    }
}

fn write_item(document: &Document, item: &Frame, depth: usize, lines: &mut Vec<String>) {
    lines.push(format!("{}item{}", "  ".repeat(depth), look(&item.look)));
    write_blocks(document, &item.blocks, depth + 1, lines);
}

fn room(space: Space) -> String {
    match (space.px.get(), space.paragraph) {
        (0.0, _) => "¶".to_owned(),
        (px, false) => format!("space {px}"),
        (px, true) => format!("space {px} ¶"),
    }
}

/// A look in braces, what it sets in a few words; nothing when it sets nothing.
fn look(look: &Look) -> String {
    let mut words = Vec::new();
    if let Some(alignment) = look.alignment {
        let side = match alignment.side {
            Side::Left => "left",
            Side::Center => "center",
            Side::Right => "right",
        };
        words.push(format!("align {side}{}", if alignment.boxes { "+boxes" } else { "" }));
    }
    if let Some(fill) = look.fill {
        words.push(format!("fill {}", hex(fill)));
    }
    if let Some(backdrop) = look.backdrop {
        words.push(format!("backdrop {:?}", backdrop.fit).to_lowercase());
    }
    let border = look.border.to_array();
    if border.iter().any(|side| side.shows()) {
        let widths: Vec<String> = border.iter().map(|side| side.width.get().to_string()).collect();
        let color = border.iter().find_map(|side| side.color).map_or("text".to_owned(), hex);
        words.push(format!("border {} {color}", widths.join(" ")));
    }
    if look.radius.iter().any(|corner| !corner.is_zero()) {
        words.push(format!("radius {}", length(look.radius[0])));
    }
    let padding = look.padding.to_array();
    if padding.iter().any(|side| !side.is_zero()) {
        let sides: Vec<String> = padding.iter().map(|side| side.get().to_string()).collect();
        words.push(format!("pad {}", sides.join(" ")));
    }
    if (look.margin_left, look.margin_right) != (Margin::None, Margin::None) {
        let margin = |margin: Margin| match margin {
            Margin::None => "0".to_owned(),
            Margin::Px(px) => px.get().to_string(),
            Margin::Auto => "auto".to_owned(),
        };
        words.push(format!("margin {} {}", margin(look.margin_left), margin(look.margin_right)));
    }
    if let Some(width) = look.width {
        words.push(format!("w {}", length(width)));
    }
    if let Some(width) = look.min_width {
        words.push(format!("min {}", width.get()));
    }
    if let Some(width) = look.max_width {
        words.push(format!("max {}", length(width)));
    }
    if let Some(height) = look.height {
        words.push(format!("h {}", height.get()));
    }
    if look.grow > 0 {
        words.push(format!("grow {}", f32::from(look.grow) / 100.0));
    }
    if let Some(cross) = look.cross {
        words.push(format!("self {cross:?}").to_lowercase());
    }
    if words.is_empty() { String::new() } else { format!("{{{}}}", words.join(", ")) }
}

fn length(length: Length) -> String {
    match length {
        Length::Px(px) => px.get().to_string(),
        Length::Percent(_) => format!("{}%", length.fraction().unwrap_or(0.0) * 100.0),
    }
}

fn hex(color: Color) -> String {
    let alpha = if color.a == 255 { String::new() } else { format!("{:02x}", color.a) };
    format!("#{:02x}{:02x}{:02x}{alpha}", color.r, color.g, color.b)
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
    match (image.width, image.height) {
        (Some(width), Some(height)) => description.push_str(&format!(" {}x{}", length(width), height.get())),
        (Some(width), None) => description.push_str(&format!(" {} wide", length(width))),
        (None, Some(height)) => description.push_str(&format!(" {} high", height.get())),
        (None, None) => {}
    }
    description.push_str(&look(&image.look));
    if let Some(link) = &image.link {
        description.push_str(&format!(" -> {link}"));
    }
    description
}

/// The text with its styles and links marked.
fn inline(text: &Text) -> String {
    const CLOSES: u8 = 0;
    const PICTURE: u8 = 1;
    const OPENS: u8 = 2;
    let content = text.content();
    // (position, rank, marker): at one position, closing marks come first, then pictures, then
    // opening marks.
    let mut marks: Vec<(usize, u8, String)> = Vec::new();
    for styled in text.styles() {
        let marker = markers(styled.style);
        marks.push((styled.range.start, OPENS, marker.clone()));
        marks.push((styled.range.end, CLOSES, marker.chars().rev().collect()));
    }
    for link in text.links() {
        marks.push((link.range.start, OPENS, "[".into()));
        marks.push((link.range.end, CLOSES, format!("]({})", link.href)));
    }
    for picture in text.pictures() {
        let alt = &picture.image.alt;
        let marker = if alt.is_empty() { "{img}".to_owned() } else { format!("{{img {alt}}}") };
        marks.push((picture.at, PICTURE, marker));
    }
    for b in text.boxes() {
        let mut inner = Vec::new();
        write_blocks(&Document::default(), &b.frame.blocks, 0, &mut inner);
        let link = b.frame.link.as_ref().map(|l| format!(" -> {l}")).unwrap_or_default();
        marks.push((b.at, PICTURE, format!("[box{}({}){link}]", look(&b.frame.look), inner.join("; "))));
    }
    marks.sort_by_key(|(position, rank, _)| (*position, *rank));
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
    // Text at no size takes no room.
    assert_eq!(outline("a<p style=\"font-size:0\">hidden&nbsp;</p>b"), "p: a\n¶\np: b");
    // Spaces beside pictures share their line.
    assert_eq!(outline("<p>&nbsp;<img src=\"cid:a\">&nbsp;<img src=\"cid:b\">&nbsp;</p>"), "line: cid:a, cid:b");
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
    assert_eq!(outline("<h1>Big</h1><h3>Small <b>bold</b></h3>text"), "h1: **Big**\n¶\nh3: **Small bold**\n¶\np: text");
    // The line break right after `<pre>` is not part of its text; the rest is kept as written.
    assert_eq!(outline("<pre>\n  a  b\r\n\tc\n</pre>"), "pre:   a  b⏎\tc");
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
        "table of 2\n  th{align center+boxes, pad 1 1 1 1}(p: Plain) | th{align center+boxes, pad 1 1 1 1}(p: **Bold**)"
    );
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
        "p: Reply\n¶\nquote\n  p: Earlier\n  ¶\n  quote\n    p: First\n  ¶\n  p: again"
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
        let said: Vec<String> = fresh
            .blocks()
            .filter_map(|block| match block {
                Block::Paragraph(text) => Some(inline(text)),
                _ => None,
            })
            .collect();
        assert_eq!(said, [says]);
        assert!(fresh.is_trimmed());
    }
}

#[test]
fn a_quote_styled_with_only_its_line_is_a_quote_and_one_designed_is_a_box() {
    // Gmail, and Yahoo after it, draw the line beside a quote with the quote's own styles: Ore
    // draws its own line, so theirs isn't drawn beside it. The room the page sets above and below
    // the quote stays: none in Gmail's, a browser's in Yahoo's.
    let gmail = "margin:0px 0px 0px 0.8ex;border-left:1px solid rgb(204,204,204);padding-left:1ex";
    let yahoo = "border-left: 2px solid rgb(16, 16, 255); margin-left: 5px; padding-left: 5px;";
    for (line, room) in [(gmail, ""), (yahoo, "\n  ¶")] {
        let html = format!(
            "<p>Reply</p><blockquote style=\"{line}\"><div>Earlier</div>\
             <blockquote style=\"{line}\">First</blockquote></blockquote><p>Thanks</p>"
        );
        assert_eq!(
            outline(&html),
            format!("p: Reply\n¶\nquote\n  p: Earlier{room}\n  quote\n    p: First\n¶\np: Thanks"),
            "{line}"
        );
        // Nor is the line's colour one the page sets: it reads on the window's own page.
        assert_eq!(from_html(&html).color_scheme(), None, "{line}");
    }
    // One set in the middle keeps a box for that, and draws no line of its own either.
    assert_eq!(
        outline(&format!("<blockquote style=\"{gmail};text-align:center\">Earlier</blockquote>")),
        "box{align center}\n  quote\n    p: Earlier"
    );
    // A quote that designs more than its line is a box the page designed.
    for (style, look) in [
        (
            "background:#f4f4f4;border-left:4px solid #cccccc;padding:8px 12px;margin:0",
            "box{fill #f4f4f4, border 0 0 0 4 #cccccc, pad 8 12 8 12}",
        ),
        ("border:1px solid #cccccc;padding-left:8px", "box{border 1 1 1 1 #cccccc, pad 0 0 0 8}"),
        ("border-left:2px solid #cccccc;border-radius:4px", "box{border 0 0 0 2 #cccccc, radius 4}"),
        ("border-left:2px solid #cccccc;max-width:400px", "box{border 0 0 0 2 #cccccc, max 402}"),
        ("border-left:2px solid #cccccc;margin-left:auto", "box{border 0 0 0 2 #cccccc, margin auto 0}"),
    ] {
        assert_eq!(
            outline(&format!("<blockquote style=\"{style}\">Earlier</blockquote>")),
            format!("{look}\n  quote\n    p: Earlier"),
            "{style}"
        );
    }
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
fn layout_tables_keep_their_grid() {
    // A cell keeps a browser's room inside it, and its paragraphs their margins, which don't
    // pass through a cell.
    assert_eq!(
        outline("<table><tr><td><p>One</p><p>Two</p></td></tr></table>"),
        "table of 1\n  td{pad 1 1 1 1}(¶; p: One; ¶; p: Two; ¶)"
    );
    assert_eq!(
        outline(
            "<table cellpadding=0 width=600><tr><td width=200><img src=\"cid:a\"></td>\
             <td valign=top><h2 style=\"margin:0\">News</h2></td></tr></table>"
        ),
        "table of 2{w 600}\n  td{w 200}(line: cid:a) | td(h2: **News**)"
    );
    // A table inside a cell is a table of its own.
    assert_eq!(
        outline(
            "<table cellpadding=0><tr><td>a</td><td><table cellpadding=0><tr><td>b</td></tr></table></td></tr></table>"
        ),
        "table of 2\n  td(p: a) | td(table of 1;   td(p: b))"
    );
}

#[test]
fn a_heading_cell_sits_as_its_page_aligns_it() {
    assert_eq!(
        outline(
            "<table cellpadding=0><tr><th align=left>Crate</th><th style=\"text-align:right\">Change</th></tr></table>"
        ),
        "table of 2\n  th{align left+boxes}(p: **Crate**) | th{align right}(p: **Change**)"
    );
}

#[test]
fn what_a_cell_holds_keeps_the_alignment_it_sets_against_the_cells() {
    // A promo's words set left in a cell its page aligned right, as LinkedIn sets them, and a
    // cell beside it that the page left as its table is.
    assert_eq!(
        outline(
            "<table cellpadding=0 cellspacing=0><tr><td style=\"text-align:right\">\
             <table cellpadding=0 cellspacing=0 style=\"text-align:left\"><tr><td>Stay updated</td></tr></table>\
             <p style=\"text-align:left;margin:0\">at a glance</p></td><td>Widget</td></tr></table>"
        ),
        "table of 2\n  td{align right}(table of 1{align left};   td(p: Stay updated); box{align left};   p: at a glance) \
         | td(p: Widget)"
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
    // A blank line before the change stays with the lines before it.
    assert_eq!(outline("Hi Nok,<br><br><big>Your month</big>"), "p: Hi Nok,⏎\u{a0}\np: Your month");
}

#[test]
fn tables_of_data_stay_tables() {
    assert_eq!(
        outline("<table><tr><th>Item</th><th>Price</th></tr><tr><td>Tea</td><td><b>50</b></td></tr></table>"),
        "table of 2\n  th{align center+boxes, pad 1 1 1 1}(p: **Item**) | th{align center+boxes, pad 1 1 1 1}(p: **Price**)\n  \
         td{pad 1 1 1 1}(p: Tea) | td{pad 1 1 1 1}(p: **50**)"
    );
    // Without headers, a cell of text in every place.
    assert_eq!(
        outline("<table><tr><td>a</td><td>b</td></tr><tr><td colspan=2>wide</td></tr></table>"),
        "table of 2\n  td{pad 1 1 1 1}(p: a) | td{pad 1 1 1 1}(p: b)\n  td*2{pad 1 1 1 1}(p: wide)"
    );
    // Cells and rows end where the next starts; a caption shows above.
    assert_eq!(
        outline("<table><caption>Totals</caption><tr><th>A<th>B<tr><td>1<td>2</table>"),
        "p: Totals\ntable of 2\n  th{align center+boxes, pad 1 1 1 1}(p: **A**) | th{align center+boxes, pad 1 1 1 1}(p: **B**)\n  \
         td{pad 1 1 1 1}(p: 1) | td{pad 1 1 1 1}(p: 2)"
    );
}

#[test]
fn a_cell_with_no_row_open_starts_a_row_of_its_own() {
    // After `</tr>` a cell is under the row before, as a browser reads it, not beside its cells.
    assert_eq!(
        outline("<table cellpadding=0><tr><td>a</td></tr><td>b</td><tr><td>c</td></tr></table>"),
        "table of 1\n  td(p: a)\n  td(p: b)\n  td(p: c)"
    );
    // Straight in its table too; the row it starts ends where the next starts.
    assert_eq!(
        outline("<table cellpadding=0><td>a<td>b<tr><td>c</table>"),
        "table of 2\n  td(p: a) | td(p: b)\n  td(p: c)"
    );
    // In a table inside a cell, the row is the inner table's own.
    assert_eq!(
        outline(
            "<table cellpadding=0><tr><td><table cellpadding=0><tr><td>a</td></tr><td>b</td></table></td></tr></table>"
        ),
        "table of 1\n  td(table of 1;   td(p: a);   td(p: b))"
    );
}

#[test]
fn pictures_come_from_the_message_its_page_or_the_web() {
    assert_eq!(
        outline(
            "<img src=\"cid:Logo%40Example.COM\" alt=\" The\nlogo \"><img src=\"data:image/png;base64,iVBORw0KGgo=\">\
             <img src=\"http://x.example/a.png\" width=\"600\" height=\"200\">"
        ),
        "line: cid:logo@example.com \"The logo\", image/png of 8 bytes, https://x.example/a.png 600x200"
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
    assert_eq!(outline("<img src=\"cid:a\"> <img src=\"cid:b\">"), "line: cid:a, cid:b");
    assert_eq!(outline("<img src=\"cid:a\"><br><img src=\"cid:b\">"), "line: cid:a\nline: cid:b");
    assert_eq!(outline("<div><img src=\"cid:a\"></div><div><img src=\"cid:b\"></div>"), "line: cid:a\nline: cid:b");
    // Among words, a picture stands where it is in their line.
    assert_eq!(outline("Text <img src=\"cid:a\"> more"), "p: Text {img} more");
    assert_eq!(outline("<a href=\"https://x.example\"><img src=\"cid:a\"></a>"), "line: cid:a -> https://x.example");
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
fn a_page_of_several_parts_reads_as_one() {
    let joined = "<html><head><style>p{}</style></head><body><p>First part</p></body></html>\
                  <div style=\"white-space: pre-wrap\">Plain part</div>\
                  <!DOCTYPE html><html><body><p>Second page</p></body></html>";
    assert_eq!(outline(joined), "p: First part\n¶\np: Plain part\n¶\np: Second page");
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

#[test]
fn a_card_keeps_its_frame_and_sits_centred_at_its_width() {
    assert_eq!(
        outline(
            "<div style=\"max-width:458px; margin:0 auto; padding:24px; border:1px solid #dadce0; \
             border-radius:8px; background:#fff\"><p style=\"margin:0\">Clicks</p></div>"
        ),
        "box{fill #ffffff, border 1 1 1 1 #dadce0, radius 8, pad 24 24 24 24, margin auto auto, max 508}\n  p: Clicks"
    );
    // Sizes that take in the padding and frame lines are the whole box's as written.
    assert_eq!(
        outline("<div style=\"width:100px; padding:10px; box-sizing:border-box\">a</div>"),
        "box{pad 10 10 10 10, w 100}\n  p: a"
    );
    assert_eq!(outline("<div style=\"width:100px; padding:10px\">a</div>"), "box{pad 10 10 10 10, w 120}\n  p: a");
    // A circle: a share of a corner that rounds it whole.
    assert_eq!(
        outline("<div style=\"width:40px; height:40px; border-radius:50%; background:#e8f0fe\">G</div>"),
        "box{fill #e8f0fe, radius 50%, w 40, h 40}\n  p: G"
    );
}

#[test]
fn margins_meet_as_the_larger_and_stay_inside_a_box_that_closes_them() {
    // Margins between blocks meet as the larger of the two.
    assert_eq!(outline("<p style=\"margin:0 0 30px\">a</p><p style=\"margin:10px 0 0\">b</p>"), "p: a\nspace 30\np: b");
    // A box without padding or frame lines passes its children's margins out; one with keeps them.
    assert_eq!(outline("<div><p>a</p></div>"), "p: a");
    assert_eq!(outline("<div style=\"padding:8px\"><p>a</p></div>"), "box{pad 8 8 8 8}\n  ¶\n  p: a\n  ¶");
}

#[test]
fn flexible_rows_set_their_boxes_side_by_side() {
    assert_eq!(
        outline(
            "<div style=\"display:flex; justify-content:space-between; align-items:center; gap:8px\">\
             <div style=\"flex:1\">Clicks</div><div style=\"margin-top:auto\">12</div><img src=\"cid:a\"></div>"
        ),
        "row [between, cross center, gap 8]\n  item{grow 1}\n    p: Clicks\n  item{self end}\n    p: 12\n  item\n    image: cid:a"
    );
    assert_eq!(
        outline("<div style=\"display:flex; flex-wrap:wrap\"><span style=\"align-self:flex-start\">a</span>b</div>"),
        "row [wrap]\n  item{self start}\n    p: a\n  item\n    p: b"
    );
}

#[test]
fn boxes_in_a_line_sit_side_by_side() {
    assert_eq!(
        outline(
            "<div style=\"text-align:center\"><div style=\"display:inline-block; width:150px\">Clicks</div> \
             <div style=\"display:inline-block; width:150px\">Views</div></div>"
        ),
        "box{align center}\n  line: box{w 150}(p: Clicks), box{w 150}(p: Views)"
    );
}

#[test]
fn a_box_in_a_line_that_draws_nothing_round_words_alone_is_those_words() {
    // Links set as boxes so their underline spans their words, with a dot between them: one line.
    assert_eq!(
        outline(
            "<p><a href=\"https://a.example\" style=\"display:inline-block\">Manage alerts</a> · \
             <a href=\"https://b.example\" style=\"display:inline-block; text-decoration:underline\">Help</a></p>"
        ),
        "p: [Manage alerts](https://a.example) · __[Help__](https://b.example)"
    );
    // An inline badge that holds words alone stands among the words on its line.
    assert_eq!(
        outline("<p><span style=\"display:inline-block; padding:4px\">Go</span> now</p>"),
        "p: [box{pad 4 4 4 4}(p: Go)] now"
    );
    assert_eq!(
        outline("<p><span style=\"display:inline-block\"><table><tr><td>Go</td></tr></table></span></p>"),
        "line: box(table of 1;   td{pad 1 1 1 1}(p: Go))"
    );
}

#[test]
fn a_picture_behind_a_box_is_one_of_the_documents_sources() {
    let document = from_html(
        "<div style=\"background: #000 url('https://x.example/hero.png') center / cover no-repeat; height:200px\">\
         <h1 style=\"color:#fff\">Hello</h1></div>",
    );
    let Some(Block::Frame(frame)) = document.blocks.first() else { panic!("a box: {:?}", document.blocks) };
    let backdrop = frame.look.backdrop.expect("a picture behind it");
    assert_eq!(
        document.source(backdrop.source),
        Some(&ImageSource::Remote(Href::parse("https://x.example/hero.png").unwrap()))
    );
    assert_eq!(
        outline("<div style=\"background-image:url(cid:a); background-size:contain\">x</div>"),
        "box{backdrop contain}\n  p: x"
    );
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
    assert_eq!(style.size, Some(TextSize::Px(Px::new(32.0))));
    assert_eq!(style.line, Some(LineHeight::Px(Px::new(40.0))));
    assert_eq!((style.color, style.bold), (Some(Color::rgb(26, 115, 232)), true));
    assert_eq!(document.color_scheme(), Some(ColorScheme::Light), "drawn on the light page it set its colours for");
    // Relative sizes stay relative to the size the person reads at.
    let Some(Block::Paragraph(small)) = from_html("<small>fine print</small>").blocks.first().cloned() else {
        panic!("a paragraph")
    };
    assert!(matches!(small.styles()[0].style.size, Some(TextSize::Relative(share)) if share < 100));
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
    ];
    for page in pages {
        let document = from_html(&page);
        assert!(document.blocks.len() <= page.len());
    }
}

#[test]
fn thead_tbody_tfoot_colgroup_tr_styles_and_display_table_build_one_table() {
    // Regression test for the GitHub Actions CI email bug: `<thead>` with centered `<th>` followed
    // by `<tbody>` must keep all rows inside the same table (never leaking into the last `<th>`).
    let ci_html = r#"
        <table width="100%">
            <thead>
                <tr><th align="left">Status</th><th align="left">Job</th><th align="right">Annotations</th></tr>
            </thead>
            <tbody>
                <tr><td>ok</td><td>CI / check (windows-latest)</td><td></td></tr>
                <tr><td>fail</td><td>CI / check (macos-latest)</td><td>2</td></tr>
                <tr><td>ok</td><td>CI / check (ubuntu-latest)</td><td></td></tr>
            </tbody>
        </table>
    "#;
    let doc = from_html(ci_html);
    let [Block::Table(table)] = doc.blocks.as_slice() else { panic!("expected single table, got {:?}", doc.blocks) };
    assert_eq!(table.rows.len(), 4, "1 header + 3 body rows:\n{}", outline(ci_html));
    assert_eq!(table.columns(), 3);
    assert_eq!(table.rows[0].len(), 3);
    assert_eq!(table.rows[0][2].blocks.len(), 1, "Annotations cell must only hold Annotations");

    // `<tfoot>` placed before `<tbody>` orders after body rows; `<colgroup><col>` sets column
    // widths; `<tr style="background:...">` paints its cells; `border-collapse: collapse`
    // deduplicates adjacent borders.
    let collapsed = r#"
        <table style="border-collapse: collapse; border: 1px solid #000">
            <colgroup><col span="2" width="120"><col width="80"></colgroup>
            <thead><tr><th>A</th><th>B</th><th>C</th></tr></thead>
            <tfoot><tr><td colspan="3">Total</td></tr></tfoot>
            <tbody>
                <tr style="background:#f6f8fa; border-bottom:1px solid #d0d7de">
                    <td style="border:1px solid #d0d7de">1</td>
                    <td style="border:1px solid #d0d7de">2</td>
                    <td style="border:1px solid #d0d7de">3</td>
                </tr>
            </tbody>
        </table>
    "#;
    let doc = from_html(collapsed);
    let [Block::Table(t)] = doc.blocks.as_slice() else { panic!("one table: {:?}", doc.blocks) };
    assert!(t.collapse);
    assert_eq!(t.col_widths, vec![Some(Length::px(120.0)), Some(Length::px(120.0)), Some(Length::px(80.0))]);
    assert_eq!(t.rows.len(), 3);
    assert_eq!(t.rows[1][0].look.fill, Some(Color::rgb(0xf6, 0xf8, 0xfa)));
    assert!(t.rows[1][0].look.border.right.shows());
    assert!(!t.rows[1][1].look.border.left.shows(), "collapsed shared right/left border deduplicated");
    assert_eq!(ore_core::document::plain(&t.rows[2][0].blocks), "Total", "tfoot placed at bottom");

    // CSS `display: table` / `table-cell`.
    let css_table = from_html(
        r#"<div style="display:table;width:100%"><div style="display:table-row"><div style="display:table-cell">L</div><div style="display:table-cell">R</div></div></div>"#,
    );
    let [Block::Table(ct)] = css_table.blocks.as_slice() else { panic!("css table: {:?}", css_table.blocks) };
    assert_eq!((ct.rows.len(), ct.columns()), (1, 2));
}

#[test]
fn css_custom_properties_logical_sides_and_inline_badges_work_as_designed() {
    let html = r#"
        <style>
            :root { --ink: #24292f; --bg: #ffffff; --pad: 16px; }
            @media (prefers-color-scheme: dark) { :root { --ink: #e6edf3; --bg: #0d1117; } }
            .card { box-sizing: border-box; background: var(--bg); color: var(--ink); margin-inline: auto; padding-inline: var(--pad); max-inline-size: 540px; }
        </style>
        <meta name="color-scheme" content="light dark">
        <div class="card">
            <p>Fix <span style="display:inline-block;padding:2px 6px;background:#ddf4ff;border-radius:12px">#47</span> today</p>
        </div>
    "#;
    let doc = from_html(html);
    let light = doc.in_window(ColorScheme::Light);
    let [Block::Frame(card)] = light.blocks.as_slice() else { panic!("card: {:?}", light.blocks) };
    assert_eq!(card.look.fill, Some(Color::WHITE));
    assert_eq!((card.look.margin_left, card.look.margin_right), (Margin::Auto, Margin::Auto));
    assert_eq!(card.look.padding.left, Px::new(16.0));
    assert_eq!(card.look.max_width, Some(Length::px(540.0)));
    let [Block::Paragraph(p)] = card.blocks.as_slice() else {
        panic!("one paragraph with inline badge: {:?}", card.blocks)
    };
    assert_eq!(p.boxes().len(), 1);
    assert_eq!(ore_core::document::plain(&card.blocks), "Fix #47 today");

    let dark = doc.in_window(ColorScheme::Dark);
    let [Block::Frame(dark_card)] = dark.blocks.as_slice() else { panic!("dark card") };
    assert_eq!(dark_card.look.fill, Some(Color::rgb(0x0d, 0x11, 0x17)));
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
