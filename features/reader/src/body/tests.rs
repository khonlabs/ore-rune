use ore_core::document::{
    Atom, Block, Case, Cell, Color, ColorScheme, Frame, Href, Image, ImageSource, Length, LineHeight, Look, Margin, Px,
    Row, SourceId, Style, Styled, Table, Text, TextPicture, TextSize, Tracking, VerticalAlign,
};
use ore_core::{Document, MessageId};
use ore_ui::prose::{self, TextScale};
use ore_ui::{Contrast, PaneStyle};
use rune::{ElementInfo, Runtime};

use crate::tests::{Host, runtime, settle};

fn paragraph(content: &str) -> Block {
    Block::Paragraph(Text::plain(content))
}

/// A box of `look` holding `blocks`.
fn frame(look: Look, blocks: Vec<Block>) -> Frame {
    Frame { look, blocks, ..Frame::default() }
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
    let light = rt.state.theme.scheme(true, Contrast::Standard, PaneStyle::Separate).pages.light.clone();
    assert_eq!(body(&rt, open).fill, light.c.page, "a white page, even in the dark");
    assert_eq!(words(&rt, "Thanks").text_color, Some(light.c.text_base), "in the light page's ink");

    let (mut rt, open) = runtime(Document::new(vec![paragraph("Thanks")], Vec::new()));
    rt.update(|host, _| host.dark = true);
    settle(&mut rt);
    let dark = rt.state.theme.scheme(true, Contrast::Standard, PaneStyle::Separate).kit.c.text_base;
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
    let pages = rt.state.theme.scheme(false, Contrast::Standard, PaneStyle::Separate).pages.clone();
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

/// A cell `width` points wide that holds nothing: room its page keeps beside a column.
fn gutter(width: f32) -> Cell {
    Cell { look: Look { width: Some(Length::px(width)), ..Look::default() }, ..Cell::new(Vec::new()) }
}

/// The middle of `rect` across.
fn middle([x, _, width, _]: [f32; 4]) -> f32 {
    x + width / 2.0
}

#[test]
fn a_table_its_page_gave_no_width_is_as_wide_as_what_it_holds_where_its_margins_put_it() {
    // Words between gutters 8 points wide, as a page keeps a card off the sides of a narrow window.
    let centred = Look { margin_left: Margin::Auto, margin_right: Margin::Auto, ..Look::default() };
    let drawn = |look: Look, content: &str| {
        let row = vec![gutter(8.0), Cell::new(vec![paragraph(content)]), gutter(8.0)];
        let table = Table { look, rows: vec![row], ..Table::default() };
        let (rt, open) = runtime(Document::new(vec![Block::Table(table)], Vec::new()));
        (words(&rt, content), body(&rt, open).rect)
    };
    let (clicks, body) = drawn(centred, "Clicks");
    let [written, _] = clicks.text_size.expect("laid out");
    assert!(near(clicks.rect[2], written), "{:?} as wide as its words, {written}", clicks.rect);
    assert!(near(middle(clicks.rect), middle(body)), "{:?} in the middle of {body:?}", clicks.rect);

    // Kept to 300 points, words longer than that wrap in what the gutters leave of them.
    let long = ["Clicks"; 24].join(" ");
    let (wrapped, body) = drawn(Look { max_width: Some(Length::px(300.0)), ..centred }, &long);
    let line = wrapped.text_style.expect("a text").line_height;
    assert!(near(wrapped.rect[2], 300.0 - 2.0 * 8.0), "{:?}: what the gutters leave of 300", wrapped.rect);
    assert!(wrapped.rect[3] >= 2.0 * line, "on several lines of {line}: {:?}", wrapped.rect);
    assert!(near(middle(wrapped.rect), middle(body)), "{:?} in the middle of {body:?}", wrapped.rect);
}

#[test]
fn a_table_its_page_gave_a_least_width_is_that_wide_round_less_than_it() {
    let look = Look { min_width: Some(Px::new(220.0)), ..Look::default() };
    let table = Table { look, rows: vec![vec![Cell::new(vec![paragraph("Clicks")])]], ..Table::default() };
    let (rt, open) = runtime(Document::new(vec![Block::Table(table)], Vec::new()));
    let clicks = words(&rt, "Clicks").rect;
    assert!(near(clicks[0], body(&rt, open).rect[0]) && near(clicks[2], 220.0), "{clicks:?}: 220 wide at least");
}

#[test]
fn columns_their_page_gave_no_widths_are_as_wide_as_what_they_hold() {
    // A label, 13 points, then a sentence, on a table across the message: the label's column is
    // as wide as the label, and the sentence has the rest.
    let sentence = ["This is a copy of an alert sent to another address"; 4].join(". ");
    let table = Table {
        look: Look { width: Some(Length::percent(100.0)), ..Look::default() },
        rows: vec![vec![Cell::new(vec![paragraph("Note")]), gutter(13.0), Cell::new(vec![paragraph(&sentence)])]],
        ..Table::default()
    };
    let (rt, open) = runtime(Document::new(vec![Block::Table(table)], Vec::new()));
    let [x, _, width, _] = body(&rt, open).rect;
    let (note, sentence) = (words(&rt, "Note"), words(&rt, &sentence));
    let [written, _] = note.text_size.expect("laid out");
    assert!(near(note.rect[0], x) && near(note.rect[2], written), "{:?} as wide as its word, {written}", note.rect);
    assert!(near(sentence.rect[0], x + written + 13.0), "{:?}: 13 points after the label", sentence.rect);
    assert!(near(sentence.rect[0] + sentence.rect[2], x + width), "{:?} to the end of {width}", sentence.rect);
    let line = sentence.text_style.expect("a text").line_height;
    assert!(sentence.rect[3] >= 2.0 * line, "on several lines of {line}: {:?}", sentence.rect);
}

#[test]
fn a_table_with_every_column_in_points_and_no_width_of_its_own_is_as_wide_as_they_are_together() {
    let sized = |content: &str, width: f32| Cell { blocks: vec![paragraph(content)], ..gutter(width) };
    let table = Table { rows: vec![vec![sized("Bed", 100.0), sized("Crop", 60.0)]], ..Table::default() };
    let (rt, open) = runtime(Document::new(vec![Block::Table(table)], Vec::new()));
    let [x, ..] = body(&rt, open).rect;
    let (bed, crop) = (words(&rt, "Bed").rect, words(&rt, "Crop").rect);
    assert!(near(bed[0], x) && near(bed[2], 100.0), "{bed:?}: 100 points from {x}");
    assert!(near(crop[0], x + 100.0) && near(crop[2], 60.0), "{crop:?}: 60 points after it, not what is left");
}

#[test]
fn a_box_in_a_line_round_a_table_is_as_wide_as_its_share_of_a_column_asks() {
    // A promo set as a box in a line, round a table across it: words, then a picture's column that
    // is half the table. As on the web, the table is as wide as its halves must be to hold the
    // words, not as wide as the words alone.
    let half = Cell {
        look: Look { width: Some(Length::percent(50.0)), ..Look::default() },
        ..Cell::new(vec![paragraph("Widget")])
    };
    let table = Table {
        look: Look { width: Some(Length::percent(100.0)), ..Look::default() },
        rows: vec![vec![Cell::new(vec![paragraph("Stay updated at a glance")]), half]],
        ..Table::default()
    };
    let promo = Block::Inline(vec![Atom::Frame(frame(Look::default(), vec![Block::Table(table)]))]);
    let (rt, open) = runtime(Document::new(vec![promo], Vec::new()));
    let [x, _, width, _] = body(&rt, open).rect;
    let font =
        prose::body(&rt.state.theme.scheme(false, Contrast::Standard, PaneStyle::Separate).kit, TextScale::ACTUAL);
    let (written, _) = rune::text::measure("Stay updated at a glance", &[], font, None);
    assert!(2.0 * written < width, "the halves fit the message: {written} in {width}");
    let (stay, widget) = (words(&rt, "Stay updated at a glance"), words(&rt, "Widget").rect);
    let line = stay.text_style.expect("a text").line_height;
    assert!(near(stay.rect[0], x) && near(stay.rect[3], line), "{:?} on one line of {line}", stay.rect);
    assert!(near(widget[0], x + written) && near(widget[2], written), "{widget:?}: the other half, {written} wide");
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
    let kit = rt.state.theme.scheme(false, Contrast::Standard, PaneStyle::Separate).kit.clone();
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
    let set = thai.text_style.expect("a text");
    let [left, _, drawn, tall] = thai.rect;
    assert!(left >= x && left + drawn <= x + width + 0.5, "{:?} within {x}..{}", thai.rect, x + width);
    // On as many lines as its words need at that width, however wide this system's Thai font is.
    let kit = rt.state.theme.scheme(false, Contrast::Standard, PaneStyle::Separate).kit.clone();
    let style = ore_ui::prose::body(&kit, TextScale::default());
    assert!(near(style.size, set.size), "measured at {} as drawn at {}", style.size, set.size);
    let (natural, _) = rune::text::measure(&long, &[], style, None);
    let lines = ((natural - 1.0) / drawn).ceil();
    assert!(lines >= 2.0, "{natural} wide on one line: too short to wrap in {drawn}");
    assert!(tall >= lines * set.line_height - 0.5, "{tall} tall: on {lines} lines of {}", set.line_height);
}

/// A picture `width` by `height` points standing at `at` among a line's words, with 16 points of
/// room either side, set in the middle of the line.
fn standing(at: usize, [width, height]: [f32; 2]) -> TextPicture {
    let room = Margin::Px(Px::new(16.0));
    let image = Image {
        source: SourceId(0),
        width: Some(Length::px(width)),
        height: Some(Px::new(height)),
        look: Look { margin_left: room, margin_right: room, ..Look::default() },
        vertical: Some(VerticalAlign::Middle),
        ..Image::default()
    };
    TextPicture { at, image }
}

#[test]
fn a_picture_among_words_stands_between_them_in_their_line() {
    let footer = Text::plain("Privacy NoticeSupport").with_pictures(vec![standing(14, [4.0, 4.0])]);
    let document = Document::new(vec![Block::Paragraph(footer)], vec![ImageSource::Attached("dot@x".into())]);
    let (mut rt, open) = runtime(document);
    settle(&mut rt);
    let line = words(&rt, "Privacy NoticeSupport").rect;
    let font =
        prose::body(&rt.state.theme.scheme(false, Contrast::Standard, PaneStyle::Separate).kit, TextScale::ACTUAL);
    assert!(near(line[3], font.line_height), "the words and their dot on one line: {line:?}");

    let ([x, y, width, height], _) = rt.presented(&format!("reader-picture-{}-0", open.0)).expect("the dot shows");
    let (before, _) = rune::text::measure("Privacy Notice", &[], font, None);
    assert!(near(x, line[0] + before + 16.0), "16 points after the words before it: {x} after {line:?}");
    assert_eq!((width, height), (4.0, 4.0));
    let middle = y + height / 2.0;
    assert!(middle > line[1] && middle < line[1] + line[3], "within the line: {y} in {line:?}");
}

#[test]
fn a_picture_that_cant_show_keeps_the_room_its_page_set_between_the_words() {
    // A dot from the web, its height left to its picture, while pictures from the web wait.
    let TextPicture { image, .. } = standing(14, [4.0, 4.0]);
    let dot = TextPicture { at: 14, image: Image { height: None, ..image } };
    let footer = Text::plain("Privacy NoticeSupport").with_pictures(vec![dot]);
    let web = Href::parse("https://cdn.x.example/dot.png").expect("an address");
    let (mut rt, _) = runtime(Document::new(vec![Block::Paragraph(footer)], vec![ImageSource::Remote(web)]));
    settle(&mut rt);
    let font =
        prose::body(&rt.state.theme.scheme(false, Contrast::Standard, PaneStyle::Separate).kit, TextScale::ACTUAL);
    let [wide, _] = words(&rt, "Privacy NoticeSupport").text_size.expect("laid out");
    let (written, _) = rune::text::measure("Privacy NoticeSupport", &[], font, None);
    assert!(near(wide, written + 16.0 + 4.0 + 16.0), "16 points either side of its 4: {wide}, the words {written}");
}

#[test]
fn a_picture_wider_than_any_line_has_a_line_of_its_own_between_its_words() {
    let wide = Text::plain("BeforeAfter").with_pictures(vec![standing(6, [600.0, 300.0])]);
    let document = Document::new(vec![Block::Paragraph(wide)], vec![ImageSource::Attached("chart@x".into())]);
    let (mut rt, open) = runtime(document);
    settle(&mut rt);
    let (before, after) = (words(&rt, "Before").rect, words(&rt, "After").rect);
    let ([left, y, width, height], _) = rt.presented(&format!("reader-picture-{}-0", open.0)).expect("it shows");
    assert!(y >= before[1] + before[3] - 0.5, "under the words before it: {y} under {before:?}");
    assert!(after[1] >= y + height - 0.5, "over the words after it: {after:?} under {y}+{height}");
    let [x, _, room, _] = body(&rt, open).rect;
    assert!(left >= x && left + width <= x + room + 0.5, "never wider than its room");
}

#[test]
fn words_the_page_sets_in_capitals_spaced_apart_are_drawn_so_and_keep_their_letters() {
    let drawn = |style: Style, scale: TextScale| {
        let support = Text::new("Support".to_owned(), vec![Styled { range: 0..7, style }], Vec::new());
        let (mut rt, _) = runtime(Document::new(vec![Block::Paragraph(support)], Vec::new()));
        rt.update(|host, _| host.text_scale = scale);
        settle(&mut rt);
        let body = prose::body(&rt.state.theme.scheme(false, Contrast::Standard, PaneStyle::Separate).kit, scale).size;
        // The words as written are what reads out and copies.
        (words(&rt, "Support").text_size.expect("laid out")[0], body)
    };
    let (written, _) = drawn(Style::default(), TextScale::ACTUAL);
    let capitals = Style { case: Some(Case::Upper), ..Style::default() };
    let (upper, size) = drawn(capitals, TextScale::ACTUAL);
    assert!(upper > written + 4.0, "SUPPORT, {upper} wide, is wider than Support, {written}");

    let spaced = |tracking: Tracking, scale: TextScale| drawn(Style { tracking: Some(tracking), ..capitals }, scale).0;
    let letters = 7.0;
    assert!(near(spaced(Tracking::px(2.0), TextScale::ACTUAL), upper + letters * 2.0), "2 points after each letter");
    assert!(near(spaced(Tracking::em(0.1), TextScale::ACTUAL), upper + letters * size / 10.0), "a tenth of its size");
    let larger = TextScale::nearest(150);
    let (upper, _) = drawn(capitals, larger);
    assert!(near(spaced(Tracking::px(2.0), larger), upper + letters * 3.0), "the room grows with the words");
}

#[test]
fn runs_the_page_keeps_on_one_line_break_only_between_each_other() {
    // Two runs, each narrower than the line, side by side too wide for it.
    let run = "Terms of Service ".repeat(5);
    let content = format!("{run}{}", run.trim_end());
    let (first, second) = (0..run.len() - 1, run.len()..content.len());
    let kept = Text::plain(content.clone()).with_unbroken(vec![first, second]);
    let (mut rt, _) = runtime(Document::new(vec![Block::Paragraph(kept)], Vec::new()));
    settle(&mut rt);
    let font =
        prose::body(&rt.state.theme.scheme(false, Contrast::Standard, PaneStyle::Separate).kit, TextScale::ACTUAL);
    let (one, _) = rune::text::measure(run.trim_end(), &[], font, None);
    let line = words(&rt, &content);
    assert!(one < line.rect[2] && 2.0 * one > line.rect[2], "{one} each in a line {:?} wide", line.rect[2]);

    let [wide, tall] = line.text_size.expect("laid out");
    assert!(near(tall, 2.0 * font.line_height), "a line for each: {tall}");
    assert!(near(wide, one), "the first line ends where its run does: {wide}, not {one}");
}

#[test]
fn words_standing_in_for_a_picture_keep_within_its_frame_and_show_whole_when_cut() {
    // Pictures from the web, waiting to be let in, each in a box as wide as `room`.
    let boxed = |n: u32, alt: &str, [width, height]: [f32; 2], room: f32| {
        let picture = Image {
            source: SourceId(n),
            alt: alt.to_owned(),
            width: Some(Length::px(width)),
            height: Some(Px::new(height)),
            ..Image::default()
        };
        Block::Frame(frame(
            Look { width: Some(Length::px(room)), ..Look::default() },
            vec![Block::Inline(vec![Atom::Image(picture)])],
        ))
    };
    let sentence = "Celebrate the season with forty percent off";
    let blocks = vec![
        boxed(0, "One", [44.0, 44.0], 26.0),
        boxed(1, sentence, [120.0, 60.0], 120.0),
        boxed(2, sentence, [200.0, 20.0], 200.0),
    ];
    let web = |n: u32| ImageSource::Remote(Href::parse(&format!("https://cdn.x.example/{n}.png")).expect("an address"));
    let (mut rt, open) = runtime(Document::new(blocks, (0..3).map(web).collect()));
    settle(&mut rt);
    let font = rt.state.theme.scheme(false, Contrast::Standard, PaneStyle::Separate).kit.ty.small;
    let stand_in = |n: usize| {
        let frame = rt.presented(&format!("reader-picture-{}-{n}", open.0)).expect("its frame shows").0;
        let elements = rt.elements();
        let words = elements.iter().find(|e| e.text.is_some() && starts_within(frame, e.rect));
        let words = words.unwrap_or_else(|| panic!("words in {frame:?}")).clone();
        let [wide, tall] = words.text_size.expect("laid out");
        assert!(wide <= words.rect[2] + 0.5, "{:?}: {wide} wide in {:?}", words.text, words.rect);
        assert!(words.rect[0] + words.rect[2] <= frame[0] + frame[2] + 0.5, "{:?} within {frame:?}", words.rect);
        (words, tall)
    };

    // A word wider than its line ends in "…", the whole of it shown on hover.
    let (one, _) = stand_in(0);
    assert!(one.text_cut, "One is cut short in its 26 points");
    assert_eq!(one.help.as_deref(), Some("One"));

    // Words that fit show whole, with nothing more to show.
    let (whole, tall) = stand_in(1);
    assert!(!whole.text_cut && whole.help.is_none(), "{whole:?}");
    assert!(tall > font.line_height, "wrapped over lines: {tall}");

    // No more lines than fit in the height the page gave the picture.
    let (slim, tall) = stand_in(2);
    assert!(near(tall, font.line_height), "one line in 20 points: {tall}");
    assert!(slim.text_cut);
    assert_eq!(slim.help.as_deref(), Some(sentence));
}

/// Whether `inner` starts within `outer`, across and down.
fn starts_within(outer: [f32; 4], inner: [f32; 4]) -> bool {
    inner[0] >= outer[0] && inner[0] < outer[0] + outer[2] && inner[1] >= outer[1] && inner[1] < outer[1] + outer[3]
}

#[test]
fn greedy_percent_and_tiny_pixel_columns_keep_their_words_whole() {
    let cell = |content: &str, width: Option<Length>| Cell {
        look: Look { width, ..Look::default() },
        ..Cell::new(vec![paragraph(content)])
    };
    let table = Table {
        look: Look { width: Some(Length::percent(100.0)), ..Look::default() },
        rows: vec![vec![
            cell("Status", Some(Length::px(1.0))),
            cell("CI / check (windows-latest)", Some(Length::percent(100.0))),
            cell("2", None),
        ]],
        ..Table::default()
    };
    let (rt, open) = runtime(Document::new(vec![Block::Table(table)], Vec::new()));
    let [x, _, width, _] = body(&rt, open).rect;
    let status = words(&rt, "Status").rect;
    let job = words(&rt, "CI / check (windows-latest)").rect;
    let two = words(&rt, "2").rect;
    let font =
        prose::body(&rt.state.theme.scheme(false, Contrast::Standard, PaneStyle::Separate).kit, TextScale::ACTUAL);
    let (status_w, _) = rune::text::measure("Status", &[], font, None);
    assert!(status[2] >= status_w - 0.5, "Status not squished to 1px: {status:?} < {status_w}");
    assert!(near(status[1], job[1]) && near(job[1], two[1]), "all cells on one row");
    assert!(job[2] > 0.5 * width, "100% column took remaining room: {job:?} in {width} from {x}");
}

#[test]
fn inline_badge_stays_on_the_same_line_with_surrounding_words() {
    let badge = Frame {
        look: Look {
            fill: Some(Color::rgb(221, 244, 255)),
            padding: ore_core::document::Sides::all(Px::new(4.0)),
            ..Look::default()
        },
        blocks: vec![paragraph("#47")],
        ..Frame::default()
    };
    let text = Text::plain("Fix  today").with_boxes(vec![ore_core::document::TextBox { at: 4, frame: badge }]);
    let (rt, _) = runtime(Document::new(vec![Block::Paragraph(text)], Vec::new()));
    let line = words(&rt, "Fix  today").rect;
    let pill = words(&rt, "#47").rect;
    assert!(
        pill[1] >= line[1] - 2.0 && pill[1] + pill[3] <= line[1] + line[3] + 2.0,
        "pill {pill:?} shares line {line:?}"
    );
    assert!(pill[0] > line[0], "pill sits after 'Fix ': {pill:?} in {line:?}");
}

#[test]
fn percent_inline_blocks_sit_side_by_side_on_one_row() {
    let half = |label: &str| {
        Atom::Frame(Frame {
            look: Look { width: Some(Length::percent(50.0)), ..Look::default() },
            blocks: vec![paragraph(label)],
            vertical: Some(VerticalAlign::Top),
            ..Frame::default()
        })
    };
    let row = Block::Inline(vec![half("Left column"), half("Right column")]);
    let (rt, open) = runtime(Document::new(vec![row], Vec::new()));
    let [x, _, width, _] = body(&rt, open).rect;
    let (left, right) = (words(&rt, "Left column").rect, words(&rt, "Right column").rect);
    assert!(near(left[1], right[1]), "50%+50% sits on one row: {left:?} vs {right:?}");
    assert!(near(left[0], x) && near(right[0], x + width / 2.0), "halves across {width}");
}

/// What a body trims, and the pill that shows it.
mod trimmed {
    use ore_core::chat::ConversationView;
    use ore_core::document::{Block, Space, Text};
    use ore_core::{Document, MessageId};
    use rune::Runtime;

    use crate::tests::{Host, runtime, settle, texts};

    const INTRODUCTION: &str = "On Fri, 4 Dec 2026 at 16:49, Pimpaka Paengthit <pimpaka@ore.example> wrote:";

    fn paragraph(content: &str) -> Block {
        Block::Paragraph(Text::plain(content))
    }

    /// An answer: what its sender wrote, then the message it answers quoted under the usual line,
    /// then `sign_off` under that, where there is one.
    fn answer(sign_off: Option<&str>) -> Document {
        let mut blocks = vec![
            paragraph("Thank you so much for the offer!"),
            Block::Space(Space::PARAGRAPH),
            paragraph(INTRODUCTION),
            Block::Quote(vec![paragraph("Congratulations on the internship.")]),
        ];
        if let Some(sign_off) = sign_off {
            blocks.extend([Block::Space(Space::PARAGRAPH), paragraph(sign_off)]);
        }
        Document::new(blocks, Vec::new())
    }

    fn pill(message: MessageId) -> String {
        format!("reader-trimmed-{}", message.0)
    }

    fn content(message: MessageId) -> String {
        format!("{}-content", pill(message))
    }

    fn shows(rt: &Runtime<Host>, words: &str) -> bool {
        texts(rt).iter().any(|text| text == words)
    }

    /// Where the element keyed `key`, or the text reading `words`, is drawn.
    fn top(rt: &Runtime<Host>, found: impl Fn(&rune::ElementInfo) -> bool) -> f32 {
        rt.elements().into_iter().find(|e| !e.exiting && found(e)).expect("it is drawn").rect[1]
    }

    fn press(rt: &mut Runtime<Host>, key: &str) {
        assert!(rt.find(key).is_some(), "{key} is shown");
        rt.click(key);
        settle(rt);
    }

    fn expanded(rt: &Runtime<Host>, key: &str) -> Option<bool> {
        rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key))?.expanded
    }

    #[test]
    fn a_reply_trims_what_it_quotes_behind_three_dots_that_show_it_in_place_and_hide_it_again() {
        let (mut rt, open) = runtime(answer(None));
        assert!(shows(&rt, "Thank you so much for the offer!"));
        assert!(!shows(&rt, INTRODUCTION), "the line over the quote is trimmed");
        assert!(!shows(&rt, "Congratulations on the internship."), "and the quote");
        assert_eq!(expanded(&rt, &pill(open)), Some(false));
        assert!(rt.find(&content(open)).is_none());

        press(&mut rt, &pill(open));
        assert_eq!(expanded(&rt, &pill(open)), Some(true));
        assert!(rt.find(&content(open)).is_some());
        assert!(shows(&rt, INTRODUCTION) && shows(&rt, "Congratulations on the internship."));
        let said = top(&rt, |e| e.text.as_deref() == Some("Thank you so much for the offer!"));
        let dots = top(&rt, |e| e.key.as_deref() == Some(pill(open).as_str()));
        let trimmed = top(&rt, |e| e.text.as_deref() == Some(INTRODUCTION));
        assert!(said < dots && dots < trimmed, "what it trims shows under the dots, where it was");

        press(&mut rt, &pill(open));
        assert_eq!(expanded(&rt, &pill(open)), Some(false));
        assert!(!shows(&rt, "Congratulations on the internship."), "trimmed again");
    }

    #[test]
    fn a_sign_off_under_the_quote_stays_where_its_sender_wrote_it() {
        let (mut rt, open) = runtime(answer(Some("Thanathip")));
        let dots = |rt: &Runtime<Host>| top(rt, |e| e.key.as_deref() == Some(pill(open).as_str()));
        let sign_off = |rt: &Runtime<Host>| top(rt, |e| e.text.as_deref() == Some("Thanathip"));
        assert!(dots(&rt) < sign_off(&rt), "under the dots");

        let before = dots(&rt);
        press(&mut rt, &pill(open));
        assert_eq!(dots(&rt), before, "nothing above the dots moves");
        let quote = top(&rt, |e| e.text.as_deref() == Some("Congratulations on the internship."));
        assert!(quote < sign_off(&rt), "the quote comes between them");
    }

    #[test]
    fn a_message_that_trims_nothing_has_no_dots() {
        let (rt, open) = runtime(Document::new(vec![paragraph("Lunch at noon?")], Vec::new()));
        assert!(rt.find(&pill(open)).is_none());
        assert!(shows(&rt, "Lunch at noon?"));
    }

    #[test]
    fn what_the_person_showed_shows_in_either_view_until_the_reader_leaves_the_conversation() {
        let (mut rt, open) = runtime(answer(None));
        press(&mut rt, &pill(open));
        rt.update(|host, _| host.conversation_view = ConversationView::Chat);
        settle(&mut rt);
        assert_eq!(expanded(&rt, &pill(open)), Some(true), "the bubble shows it too");
        assert!(shows(&rt, "Congratulations on the internship."));

        rt.update(|host, _| host.reader.leave());
        settle(&mut rt);
        assert!(!rt.state.reader.shows_trimmed(open));
    }
}
