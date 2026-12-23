//! How a page is set: its colours, sizes and widths, in the window and the room it is read in.

use ore_core::document::READING;
use ore_ui::prose;

use super::*;

const PAPER: &str = "background:#e8f0fe";

#[test]
fn a_page_that_sets_colours_is_drawn_on_the_light_page_in_either_appearance() {
    let drawn = |html: &str| {
        let rt = Host { dark: true, ..Host::of(html) }.open(600.0);
        let scheme = rt.state.scheme();
        (keyed(&rt, "body").fill, words(&rt, "Thanks").text_color, scheme.pages.light.c, scheme.kit.c)
    };
    let (page, ink, light, _) = drawn(&format!("<div style=\"{PAPER}\">Clicks</div>Thanks"));
    assert_eq!((page, ink), (light.page, Some(light.text_base)), "a white page, even in the dark");
    let (page, ink, _, dark) = drawn("Thanks");
    assert_eq!((page.a, ink), (0.0, Some(dark.text_base)), "Ore's own page shows through words alone");
    // A frame that says no colour is Ore's to draw, and leaves the page the window's.
    let (page, ..) = drawn("<table border=\"1\"><tr><td>a</td></tr></table><hr noshade>Thanks");
    assert_eq!(page.a, 0.0);
}

#[test]
fn a_page_that_reads_in_both_schemes_is_read_the_windows_way_on_its_page() {
    let html = "<style>:root{color-scheme:light dark}.night{display:none}\
                @media(prefers-color-scheme:dark){.day{display:none}.night{display:block}}</style>\
                <p class=day>By day</p><p class=night>By night</p>";
    let mut rt = open(html);
    let pages = rt.state.scheme().pages.clone();
    assert_eq!(keyed(&rt, "body").fill, pages.light.c.page, "the light reading on the light page");
    assert_eq!(words(&rt, "By day").text_color, Some(pages.light.c.text_base));
    rt.update(|host, _| host.dark = true);
    settle(&mut rt);
    assert_eq!(keyed(&rt, "body").fill, pages.dark.c.page, "its own dark reading on the dark page");
    assert_eq!(words(&rt, "By night").text_color, Some(pages.dark.c.text_base));
    assert!(!shows(&rt, "By day"));
}

#[test]
fn a_page_is_read_at_the_width_of_its_room_and_of_the_text_in_it() {
    let html = "<style>.small{display:none}@media(max-width:480px){.wide{display:none}.small{display:block}}</style>\
                <p class=wide>Wide</p><p class=small>Small</p>";
    let reads = |width: f32, room: Room, percent: i64| {
        let rt = Host { room, scale: TextScale::nearest(percent), ..Host::of(html) }.open(width);
        if shows(&rt, "Wide") { "wide" } else { "small" }
    };
    assert_eq!(reads(600.0, Room::Across, 100), "wide");
    assert_eq!(reads(400.0, Room::Across, 100), "small");
    assert_eq!(reads(900.0, Room::Within(400.0), 100), "small", "a bubble is a small screen");
    assert_eq!(reads(600.0, Room::Across, 150), "small", "text half as large again has a third less room");
}

#[test]
fn words_nobody_designed_are_set_in_ores_type_and_grow_in_their_room() {
    let set = |percent: i64| {
        let scale = TextScale::nearest(percent);
        let rt = Host { scale, ..Host::of("<h1>Notes</h1><p>Hello</p><pre>let x</pre>") }.open(600.0);
        let kit = &rt.state.scheme().kit;
        let of = |text: &str| words(&rt, text).text_style.map(|style| style.size);
        let own = [prose::heading(kit, 1, scale), prose::body(kit, scale), prose::preformatted(kit, scale)];
        assert_eq!([of("Notes"), of("Hello"), of("let x")], own.map(|style| Some(style.size)));
        let body = keyed(&rt, "body").rect;
        assert_eq!((body[0], words(&rt, "Hello").rect[0]), (0.0, 0.0), "from the edge of its room");
    };
    set(100);
    set(150);
    // Sizes a page gives in shares are of the text the reader sets unasked.
    assert_eq!(
        prose::body(&Theme::ore().scheme(false, Contrast::Standard, PaneStyle::Separate).kit, TextScale::ACTUAL).size,
        READING
    );
}

#[test]
fn a_design_grows_whole() {
    let html = format!("<div style=\"{PAPER};width:200px;height:50px;font-size:20px\">Clicks</div>");
    let drawn = |percent: i64| {
        let rt = Host { scale: TextScale::nearest(percent), ..Host::of(&html) }.open(600.0);
        let fill = rt.state.document.blocks.len();
        assert_eq!(fill, 1);
        let words = words(&rt, "Clicks");
        let card = find(&rt, |element| element.fill.a > 0.0 && element.key.is_none()).expect("the card shows").rect;
        (words.text_style.map(|style| style.size), card)
    };
    // Past the room a browser keeps at a window's edges.
    assert_eq!(drawn(100), (Some(20.0), [8.0, 8.0, 200.0, 50.0]));
    assert_eq!(drawn(150), (Some(30.0), [12.0, 12.0, 300.0, 75.0]));
}

#[test]
fn a_page_too_wide_for_its_room_is_drawn_smaller_and_past_that_scrolls() {
    // Widths a page sets give way to its room, but not the padding of its cells.
    let drawn = |cells: usize| {
        let cell = "<td style=\"padding:0 100px;background:#eee\">Clicks</td>";
        let row = format!("<table cellspacing=0 width=2000><tr>{}</tr></table>", cell.repeat(cells));
        let rt = Host::of(&row).open(600.0);
        let size = words(&rt, "Clicks").text_style.expect("a text").size;
        (size, find(&rt, |element| element.scroll_axes[0]).is_some())
    };
    assert_eq!(drawn(2), (14.0, false));
    let (size, scrolls) = drawn(3);
    assert!(size < 13.0 && size > 14.0 * 0.6 && !scrolls, "smaller, and whole: {size}");
    let (size, scrolls) = drawn(8);
    assert!(near(size, 14.0 * 0.6) && scrolls, "no smaller than reads: {size}");
}

#[test]
fn a_page_in_a_bubble_is_as_wide_as_what_it_says_and_no_wider_than_its_room() {
    let wide = |html: &str| {
        let rt = Host { room: Room::Within(300.0), ..Host::of(html) }.open(900.0);
        keyed(&rt, "body").rect[2]
    };
    let short = wide("<p>Hi</p>");
    assert!(short > 5.0 && short < 30.0, "as wide as Hi: {short}");
    let long = wide(&"Lunch at noon ".repeat(20));
    assert!(long > 200.0 && long <= 300.0, "wrapped in its room: {long}");
}

#[test]
fn lines_are_drawn_where_they_were_laid_out() {
    let html = "<div style=\"color:#333;font-size:16px;line-height:24px;width:200px;text-align:right\">\
                The quick brown fox jumps over the lazy dog and runs</div>";
    let rt = open(html);
    let text = "The quick brown fox jumps over the lazy dog and runs";
    let count = lines(&rt, text).len();
    assert!(count >= 2);
    let [x, y, width, height] = words(&rt, text).rect;
    assert_eq!([x, y, width, height], [8.0, 8.0, 200.0, 24.0 * count as f32]);
    let [reach, tall] = words(&rt, text).text_size.expect("laid out");
    // The space that ends a line hangs past it.
    assert!(near(tall, height) && reach <= 206.0, "{reach} by {tall} in {width} by {height}");
}

#[test]
fn capitals_and_room_between_letters_are_drawn_over_the_words_as_written() {
    let wide = |style: &str| {
        let rt = open(&format!("<div style=\"color:#333;{style}\">Support</div>"));
        words(&rt, "Support").text_size.expect("laid out")[0]
    };
    let (written, upper) = (wide(""), wide("text-transform:uppercase"));
    assert!(upper > written + 4.0, "SUPPORT, {upper} wide, is wider than Support, {written}");
    let spaced = wide("text-transform:uppercase;letter-spacing:2px");
    assert!(near(spaced, upper + 14.0), "2 points after each letter: {spaced}");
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
    let sentence = THAI.concat();
    let mut ends = vec![0];
    for word in THAI {
        ends.push(ends.last().copied().unwrap_or_default() + word.len());
    }
    for width in [120.0, 200.0, 333.0] {
        let rt = Host::of(&format!("<p>{sentence}</p>")).open(width);
        let drawn = lines(&rt, &sentence);
        assert!(drawn.len() > 1, "{sentence} wraps at {width}");
        let mut end = 0;
        for line in &drawn {
            end += line.len();
            assert!(ends.contains(&end), "{line:?} ends within a word at {width}");
        }
        let [reach, _] = words(&rt, &sentence).text_size.expect("laid out");
        assert!(reach <= width + 0.5, "{reach} wide in {width}");
    }
}
