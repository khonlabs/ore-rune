use ore_core::document::{
    Block, Cell, Color, ColorScheme, Frame, Length, LineHeight, Look, Margin, Px, Row, Style, Styled, Table, Text,
    TextSize,
};
use ore_core::{Document, MessageId};
use ore_ui::Contrast;
use ore_ui::prose::TextScale;
use rune::{ElementInfo, Runtime};

use super::tables::shares;
use crate::tests::{Host, runtime, settle};

fn paragraph(content: &str) -> Block {
    Block::Paragraph(Text::plain(content))
}

/// A box of `look` holding `blocks`.
fn frame(look: Look, blocks: Vec<Block>) -> Frame {
    Frame { look, blocks, link: None }
}

/// The body of `open`, as drawn.
fn body(rt: &Runtime<Host>, open: MessageId) -> ElementInfo {
    let key = format!("reader-body-{}", open.0);
    rt.elements().into_iter().find(|element| element.key.as_deref() == Some(key.as_str())).expect("the body shows")
}

/// The text that reads `words`, as drawn.
fn words(rt: &Runtime<Host>, words: &str) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|element| !element.exiting && element.text.as_deref() == Some(words))
        .unwrap_or_else(|| panic!("{words} shows"))
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 1.0
}

#[test]
fn a_page_that_sets_colours_is_drawn_on_the_light_page_in_either_appearance() {
    let card = frame(Look { fill: Some(Color::rgb(232, 240, 254)), ..Look::default() }, vec![paragraph("Clicks")]);
    let designed = Document::new(vec![Block::Frame(card), paragraph("Thanks")], Vec::new());
    let (mut rt, open) = runtime(designed);
    rt.update(|host, _| host.dark = true);
    settle(&mut rt);
    let light = rt.state.theme.scheme(true, Contrast::Standard).pages.light.clone();
    assert_eq!(body(&rt, open).fill, light.c.page, "a white page, even in the dark");
    assert_eq!(words(&rt, "Thanks").text_color, Some(light.c.text_base), "in the light page's ink");

    let (mut rt, open) = runtime(Document::new(vec![paragraph("Thanks")], Vec::new()));
    rt.update(|host, _| host.dark = true);
    settle(&mut rt);
    let dark = rt.state.theme.scheme(true, Contrast::Standard).kit.c.text_base;
    assert_eq!(body(&rt, open).fill.a, 0.0, "Ore's own page shows through words alone");
    assert_eq!(words(&rt, "Thanks").text_color, Some(dark));
}

#[test]
fn a_page_that_reads_in_both_schemes_is_read_the_windows_way_on_its_page() {
    let reading = |fill: Color, words: &str| {
        let card = frame(Look { fill: Some(fill), ..Look::default() }, vec![paragraph(words)]);
        Document::new(vec![Block::Frame(card)], Vec::new())
    };
    let both = reading(Color::rgb(255, 255, 255), "By day")
        .drawn_in(ColorScheme::Light)
        .with_dark(reading(Color::rgb(32, 33, 36), "By night").drawn_in(ColorScheme::Dark));
    let (mut rt, open) = runtime(both);
    settle(&mut rt);
    let pages = rt.state.theme.scheme(false, Contrast::Standard).pages.clone();
    assert_eq!(body(&rt, open).fill, pages.light.c.page, "the light reading on the light page");
    assert_eq!(words(&rt, "By day").text_color, Some(pages.light.c.text_base));

    rt.update(|host, _| host.dark = true);
    settle(&mut rt);
    assert_eq!(body(&rt, open).fill, pages.dark.c.page, "its own dark reading on the dark page");
    assert_eq!(words(&rt, "By night").text_color, Some(pages.dark.c.text_base), "in the dark page's ink");
    assert!(rt.elements().iter().all(|element| element.text.as_deref() != Some("By day") || element.exiting));
}

#[test]
fn a_card_sits_centred_at_the_width_its_page_gave_it() {
    let look = Look {
        max_width: Some(Length::px(300.0)),
        margin_left: Margin::Auto,
        margin_right: Margin::Auto,
        padding: ore_core::document::Sides::all(Px::new(16.0)),
        ..Look::default()
    };
    let (rt, open) = runtime(Document::new(vec![Block::Frame(frame(look, vec![paragraph("Clicks")]))], Vec::new()));
    let [x, _, width, _] = body(&rt, open).rect;
    let clicks = words(&rt, "Clicks").rect;
    assert!(near(clicks[0], x + (width - 300.0) / 2.0 + 16.0), "{clicks:?} in {width} from {x}");
}

#[test]
fn a_least_width_wider_than_the_room_keeps_the_card_within_it() {
    // A card kept to 458 points and at least 2,000: wider at least than any message is.
    let look = Look {
        min_width: Some(Px::new(2000.0)),
        max_width: Some(Length::px(458.0)),
        margin_left: Margin::Auto,
        margin_right: Margin::Auto,
        padding: ore_core::document::Sides::all(Px::new(16.0)),
        ..Look::default()
    };
    let (rt, open) = runtime(Document::new(vec![Block::Frame(frame(look, vec![paragraph("Clicks")]))], Vec::new()));
    let [x, _, width, _] = body(&rt, open).rect;
    let clicks = words(&rt, "Clicks").rect;
    assert!(near(clicks[0], x + 16.0), "{clicks:?} where the message starts, {x}");
    assert!(clicks[0] + clicks[2] <= x + width - 16.0 + 0.5, "{clicks:?} within {width} from {x}");
}

#[test]
fn a_least_width_beyond_the_largest_wins_as_on_the_web() {
    let look = Look {
        min_width: Some(Px::new(400.0)),
        max_width: Some(Length::px(300.0)),
        margin_left: Margin::Auto,
        margin_right: Margin::Auto,
        padding: ore_core::document::Sides::all(Px::new(16.0)),
        ..Look::default()
    };
    let (rt, open) = runtime(Document::new(vec![Block::Frame(frame(look, vec![paragraph("Clicks")]))], Vec::new()));
    let [x, _, width, _] = body(&rt, open).rect;
    let clicks = words(&rt, "Clicks").rect;
    assert!(near(clicks[0], x + (width - 400.0) / 2.0 + 16.0), "{clicks:?} at 400 wide in {width} from {x}");
}

#[test]
fn a_rows_boxes_sit_side_by_side_sharing_it_as_they_grow() {
    let grows = Look { grow: 100, ..Look::default() };
    let row = Row {
        items: vec![frame(grows, vec![paragraph("Clicks")]), frame(grows, vec![paragraph("Views")])],
        ..Row::default()
    };
    let (rt, open) = runtime(Document::new(vec![Block::Row(row)], Vec::new()));
    let [x, _, width, _] = body(&rt, open).rect;
    let (clicks, views) = (words(&rt, "Clicks").rect, words(&rt, "Views").rect);
    assert!(near(clicks[1], views[1]), "on one line: {clicks:?} {views:?}");
    assert!(near(clicks[0], x));
    assert!(near(views[0], x + width / 2.0), "{views:?} halfway across {width}");
}

#[test]
fn a_tables_cells_sit_on_its_grid_at_the_widths_its_columns_were_given() {
    let cell = |words: &str, width: Option<Length>| Cell {
        look: Look { width, ..Look::default() },
        ..Cell::new(vec![paragraph(words)])
    };
    let table = Table {
        rows: vec![
            vec![cell("Page", Some(Length::percent(25.0))), cell("Clicks", None)],
            vec![cell("Home", None), cell("1.2K", None)],
        ],
        ..Table::default()
    };
    let (rt, open) = runtime(Document::new(vec![Block::Table(table)], Vec::new()));
    let [x, _, width, _] = body(&rt, open).rect;
    let (page, clicks, home) = (words(&rt, "Page").rect, words(&rt, "Clicks").rect, words(&rt, "Home").rect);
    assert!(near(page[1], clicks[1]) && home[1] > page[1], "a row, then the next under it");
    assert!(near(home[0], page[0]), "a column lines up");
    assert!(near(clicks[0] - x, width / 4.0), "{clicks:?}: the first column a quarter of {width}");
}

#[test]
fn columns_set_in_points_keep_their_share_of_the_width_the_page_made_the_table() {
    // Gutters 72 points wide either side of the words, on a table across a sheet kept to 600: the
    // words have what the gutters leave of the 600, not a third of it.
    let gutter = || Cell { look: Look { width: Some(Length::px(72.0)), ..Look::default() }, ..Cell::new(Vec::new()) };
    let table = Table {
        look: Look { width: Some(Length::percent(100.0)), ..Look::default() },
        rows: vec![vec![gutter(), Cell::new(vec![paragraph("Sign-in Code")]), gutter()]],
        ..Table::default()
    };
    let sheet = Look {
        max_width: Some(Length::px(600.0)),
        margin_left: Margin::Auto,
        margin_right: Margin::Auto,
        ..Look::default()
    };
    let page = Document::new(vec![Block::Frame(frame(sheet, vec![Block::Table(table)]))], Vec::new());
    let (rt, open) = runtime(page);
    let [x, _, width, _] = body(&rt, open).rect;
    let sheet = width.min(600.0);
    let words = words(&rt, "Sign-in Code").rect;
    assert!(near(words[0], x + (width - sheet) / 2.0 + sheet * 72.0 / 600.0), "{words:?} past a gutter of {sheet}");
    assert!(near(words[2], sheet * 456.0 / 600.0), "{words:?}: what the gutters leave of {sheet}");
}

#[test]
fn the_pages_text_sizes_follow_the_size_the_person_reads_at() {
    let style = Style {
        size: Some(TextSize::Px(Px::new(32.0))),
        line: Some(LineHeight::Px(Px::new(40.0))),
        ..Style::default()
    };
    let total = Text::new("1.2K".to_owned(), vec![Styled { range: 0..4, style }], Vec::new());
    let (mut rt, _) = runtime(Document::new(vec![Block::Paragraph(total)], Vec::new()));
    let set = |rt: &Runtime<Host>| words(rt, "1.2K").text_style.map(|style| (style.size, style.line_height));
    assert_eq!(set(&rt), Some((32.0, 40.0)));
    rt.update(|host, _| host.text_scale = TextScale::nearest(150));
    settle(&mut rt);
    assert_eq!(set(&rt), Some((48.0, 60.0)));
}

#[test]
fn columns_share_a_tables_width_as_their_page_sized_them() {
    let px = |px: f32| Some(Length::px(px));
    let percent = |percent: f32| Some(Length::percent(percent));
    assert_eq!(shares(&[px(100.0), None, percent(25.0)], Some(400.0)), [100.0, 200.0, 100.0]);
    // Without a width of its own, the table is as wide as its columns make it.
    assert_eq!(shares(&[px(100.0), px(300.0)], None), [100.0, 300.0]);
    assert_eq!(shares(&[percent(40.0), None], None), [40.0, 60.0]);
    assert_eq!(shares(&[None, None], None), [50.0, 50.0]);
    // Columns that ask for more than there is: an unset one takes what a sized one does.
    assert_eq!(shares(&[px(300.0), px(300.0), None], Some(400.0)), [300.0, 300.0, 300.0]);
}

/// A Thai sentence, written as Thai is, without spaces between its words, and its words.
/// หลีกเลี่ยง is two dictionary words, as a browser's ICU breaks it too.
const THAI: [&str; 16] = [
    "กรุณา",
    "ชำระ",
    "ค่า",
    "บริการ",
    "ภายใน",
    "วัน",
    "ที่",
    "สิบ",
    "ห้า",
    "ธันวาคม",
    "เพื่อ",
    "หลีก",
    "เลี่ยง",
    "การ",
    "ระงับ",
    "บริการ",
];

#[test]
fn thai_written_without_spaces_wraps_between_its_words() {
    let (rt, _) = runtime(Document::new(Vec::new(), Vec::new()));
    let kit = rt.state.theme.scheme(false, Contrast::Standard).kit.clone();
    let style = ore_ui::prose::body(&kit, TextScale::default());
    let sentence = THAI.concat();
    let ends: Vec<usize> = THAI
        .iter()
        .scan(0, |end, word| {
            *end += word.len();
            Some(*end)
        })
        .collect();
    for width in [120.0, 200.0, 333.0] {
        let lines = rune::text::measure_lines(&sentence, style, Some(width));
        assert!(lines.len() > 1, "{sentence} wraps at {width}");
        for (range, _) in &lines {
            let line = &sentence[range.clone()];
            assert!(ends.contains(&range.end), "{line:?} ends within a word at {width}");
            let (drawn, _) = rune::text::measure(line, &[], style, None);
            assert!(drawn <= width, "{line:?} is {drawn} wide in {width}");
        }
    }
}

#[test]
fn a_long_thai_paragraph_wraps_within_the_message() {
    let long = THAI.concat().repeat(4);
    let (rt, open) = runtime(Document::new(vec![paragraph(&long)], Vec::new()));
    let [x, _, width, _] = body(&rt, open).rect;
    let thai = words(&rt, &long);
    let line = thai.text_style.expect("a text").line_height;
    let [left, _, drawn, tall] = thai.rect;
    assert!(left >= x && left + drawn <= x + width + 0.5, "{:?} within {x}..{}", thai.rect, x + width);
    assert!(tall >= 3.0 * line, "{tall} tall: on several lines of {line}");
}
