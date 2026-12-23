//! The windows a page tells apart, by their colour scheme and their width, and its reading in each.

use ore_core::document::{Block, Color, ColorScheme, Document, Extent, ImageSource, Length, Px, Window, plain};

use super::super::document;
use super::{MAX_WIDTHS, USUAL};

const LIGHT: ColorScheme = ColorScheme::Light;
const DARK: ColorScheme = ColorScheme::Dark;

/// A wide window of `scheme`.
fn wide(scheme: ColorScheme) -> Window {
    Window::wide(scheme)
}

/// A calendar invitation as Google writes one: light and dark, with a dark theme of its own.
const INVITATION: &str = r#"<html><head>
<meta name="color-scheme" content="light dark"><meta name="supported-color-schemes" content="light dark">
<style>
  .body-container { background-color: #ffffff; }
  .primary-text { color: #3c4043; }
  @media (prefers-color-scheme: dark) {
    .body-container { background-color: #202124 !important; }
    .primary-text { color: #e8eaed !important; }
  }
</style></head>
<body><div class="body-container"><p class="primary-text">Join with Google Meet</p></div></body></html>"#;

/// The fill of the first box `blocks` draw.
fn fill(blocks: &[Block]) -> Option<Color> {
    blocks.iter().find_map(|block| match block {
        Block::Frame(frame) => frame.look.fill.or_else(|| fill(&frame.blocks)),
        _ => None,
    })
}

/// The colour of the first words `blocks` write.
fn ink(blocks: &[Block]) -> Option<Color> {
    blocks.iter().find_map(|block| match block {
        Block::Paragraph(text) => text.styles().first().and_then(|styled| styled.style.color),
        Block::Frame(frame) => ink(&frame.blocks),
        _ => None,
    })
}

#[test]
fn a_page_reading_in_both_schemes_reads_in_each_with_its_own_styles() {
    let document = document(INVITATION);
    let light = document.in_window(wide(LIGHT));
    assert_eq!(light.color_scheme(), Some(LIGHT));
    assert_eq!((fill(&light.blocks), ink(&light.blocks)), (Some(Color::WHITE), Some(Color::rgb(0x3c, 0x40, 0x43))));
    let dark = document.in_window(wide(DARK));
    assert_eq!(dark.color_scheme(), Some(DARK), "on a dark canvas");
    assert_eq!(fill(&dark.blocks), Some(Color::rgb(0x20, 0x21, 0x24)), "its dark theme");
    assert_eq!(ink(&dark.blocks), Some(Color::rgb(0xe8, 0xea, 0xed)));
}

#[test]
fn a_page_that_doesnt_say_it_reads_in_the_dark_is_read_as_written_on_white() {
    // Its dark theme is for mail programs that read it in the dark without its word: not Ore.
    let unsaid = INVITATION
        .replace("<meta name=\"color-scheme\" content=\"light dark\">", "")
        .replace("<meta name=\"supported-color-schemes\" content=\"light dark\">", "");
    let document = document(&unsaid);
    assert_eq!(document.in_window(wide(DARK)), &document, "one reading");
    assert_eq!(document.color_scheme(), Some(LIGHT), "its colours on white");
    assert_eq!(fill(&document.blocks), Some(Color::WHITE));
    let plain = super::super::super::from_html(
        "<p>Thanks</p><style>@media (prefers-color-scheme: dark) { p { color: #fff } }</style>",
    );
    assert_eq!(plain.color_scheme(), None, "words alone take the reader's colours");
}

#[test]
fn the_root_elements_color_scheme_says_it_too_and_before_the_meta() {
    let styled = |sheet: &str| document(&format!("<style>{sheet}</style><p class=\"x\">Hi</p>"));
    for sheet in [":root { color-scheme: light dark }", "html { supported-color-schemes: light dark }"] {
        assert_eq!(styled(sheet).in_window(wide(DARK)).color_scheme(), Some(DARK), "{sheet}");
    }
    let root = document(
        "<html style=\"color-scheme: light\"><meta name=\"color-scheme\" content=\"light dark\"><p>Hi</p></html>",
    );
    assert_eq!(root.in_window(wide(DARK)).color_scheme(), Some(LIGHT), "the root's own word wins");
    let normal =
        document("<html style=\"color-scheme: normal\"><meta name=\"color-scheme\" content=\"dark\">Hi</html>");
    assert_eq!(normal.color_scheme(), Some(DARK), "a root saying normal leaves it to the meta");
    let body = styled("body { color-scheme: light dark }");
    assert_eq!(body.in_window(wide(DARK)).color_scheme(), None, "only the root speaks for the page");
}

#[test]
fn a_page_reading_in_one_scheme_is_read_in_it_by_any_window() {
    let dark = document(
        "<meta name=\"color-scheme\" content=\"only dark\">\
         <style>p { color: #111 } @media (prefers-color-scheme: dark) { p { color: #eee } }</style><p>Hi</p>",
    );
    assert_eq!(dark.in_window(wide(LIGHT)), &dark, "one reading");
    assert_eq!(dark.color_scheme(), Some(DARK));
    assert_eq!(ink(&dark.blocks), Some(Color::rgb(0xee, 0xee, 0xee)), "with its styles for the dark");
    let light = document("<meta name=\"color-scheme\" content=\"light\"><p>Hi</p>");
    assert_eq!(light.in_window(wide(DARK)).color_scheme(), Some(LIGHT), "on white, though it sets no colour");
}

#[test]
fn the_first_meta_that_reads_says_it() {
    let page = |metas: &str| document(&format!("{metas}<p>Hi</p>")).in_window(wide(DARK)).color_scheme();
    assert_eq!(
        page("<meta name=\"color-scheme\" content=\"light, dark\"><meta name=\"color-scheme\" content=\"dark light\">"),
        Some(DARK)
    );
    assert_eq!(
        page("<meta name=\"COLOR-SCHEME\" content=\"light\"><meta name=\"color-scheme\" content=\"light dark\">"),
        Some(LIGHT)
    );
    assert_eq!(
        page("<meta name=\"supported-color-schemes\" content=\"light dark\">"),
        Some(DARK),
        "WebKit's first name"
    );
    assert_eq!(
        page(
            "<meta name=\"supported-color-schemes\" content=\"light dark\"><meta name=\"color-scheme\" content=\"light\">"
        ),
        Some(LIGHT)
    );
    assert_eq!(page("<meta name=\"color-scheme\">"), None);
}

#[test]
fn a_picture_swapped_for_the_dark_has_one_id_in_both_readings() {
    let document = document(
        r#"<meta name="color-scheme" content="light dark">
        <style>
          @media (prefers-color-scheme: dark) {
            .light-img { display: none !important; }
            .dark-img { display: block !important; overflow: visible !important; max-height: inherit !important;
                        visibility: inherit !important; }
          }
        </style>
        <img class="light-img" src="https://x.example/light.png" alt="Logo">
        <div class="dark-img" style="display:none; overflow:hidden; max-height:0px; visibility:hidden">
          <img src="https://x.example/dark.png" alt="Logo"></div>"#,
    );
    let remote = |address: &str| ImageSource::Remote(ore_core::document::Href::parse(address).unwrap());
    let sources = [remote("https://x.example/light.png"), remote("https://x.example/dark.png")];
    assert_eq!(document.sources(), sources, "both load, whichever shows");
    assert_eq!(document.in_window(wide(DARK)).sources(), sources);
    let shown = |scheme| {
        let images = document.in_window(wide(scheme)).images();
        images.iter().map(|image| document.source(image.source).cloned()).collect::<Vec<_>>()
    };
    assert_eq!(shown(LIGHT), [Some(sources[0].clone())]);
    assert_eq!(shown(DARK), [Some(sources[1].clone())]);
}

#[test]
fn a_sheet_for_paper_or_for_a_scheme_applies_there_alone() {
    let page = document(
        "<style>p { color: #111 }</style><style media=\"print\">p { color: #222 }</style>\
         <style media=\"(prefers-color-scheme: dark)\">p { color: #eee }</style>\
         <meta name=\"color-scheme\" content=\"light dark\"><p>Hi</p>",
    );
    assert_eq!(ink(&page.in_window(wide(LIGHT)).blocks), Some(Color::rgb(0x11, 0x11, 0x11)));
    assert_eq!(ink(&page.in_window(wide(DARK)).blocks), Some(Color::rgb(0xee, 0xee, 0xee)));
}

/// The words a light window `width` wide shows of `page`.
fn shown(page: &Document, width: f32) -> String {
    plain(&page.in_window(Window { scheme: LIGHT, width: Px::new(width) }).blocks)
}

#[test]
fn a_window_narrower_than_a_page_tells_apart_reads_it_so() {
    let page = document(
        "<style>.wide { display: inline } .narrow, .least { display: none }
           @media only screen and (max-width: 600px) { .wide { display: none } .narrow { display: inline !important } }
           @media (max-width: 360px) { .least { display: inline } }</style>
         <span class=wide>wide</span><span class=narrow>narrow</span><span class=least> least</span>",
    );
    assert_eq!(shown(&page, 1200.0), "wide");
    assert_eq!(shown(&page, 600.5), "wide");
    assert_eq!(shown(&page, 600.0), "narrow", "as wide as its rule goes");
    assert_eq!(shown(&page, 361.0), "narrow");
    assert_eq!(shown(&page, 320.0), "narrow least");
    let dark = page.in_window(Window { scheme: DARK, width: Px::new(500.0) });
    assert_eq!(plain(&dark.blocks), "narrow", "whatever its scheme");
}

#[test]
fn a_page_for_wide_windows_first_reads_as_its_wider_rules_say() {
    let page = document(
        "<style>.column { width: 100% } @media (min-width: 480px) { .column { width: 50% } }</style>
         <div class=column>a</div>",
    );
    let width = |window: f32| {
        let blocks = &page.in_window(Window { scheme: LIGHT, width: Px::new(window) }).blocks;
        let [Block::Frame(column)] = blocks.as_slice() else { panic!("a column: {blocks:?}") };
        column.look.width
    };
    assert_eq!(width(479.0), Some(Extent::Length(Length::FULL)));
    assert_eq!(width(480.0), Some(Extent::Length(Length::percent(50.0))));
    assert_eq!(width(f32::MAX), width(480.0));
}

#[test]
fn windows_a_page_reads_alike_in_share_one_reading() {
    // Rules of narrow windows for nothing the page has.
    let page = document("<style>@media (max-width: 600px) { .none { color: red } }</style><p>Hi</p>");
    let narrow = Window { scheme: DARK, width: Px::new(320.0) };
    assert!(std::ptr::eq(page.in_window(narrow), &page));
    let schemes = document(
        "<meta name=color-scheme content=\"light dark\">
         <style>@media (max-width: 600px) { p { font-size: 20px } }</style><p>Hi</p>",
    );
    let size = |scheme, width| {
        let read = schemes.in_window(Window { scheme, width: Px::new(width) });
        (read.color_scheme(), read.blocks.iter().find_map(Block::text).and_then(|text| text.base().size))
    };
    assert_eq!(size(LIGHT, 500.0), (Some(LIGHT), Some(Px::new(20.0))));
    assert_eq!(size(DARK, 500.0), (Some(DARK), Some(Px::new(20.0))));
    assert_eq!(size(DARK, 700.0), (Some(DARK), None));
}

#[test]
fn a_page_telling_many_widths_apart_is_read_at_those_most_of_its_rules_do() {
    let rule = |width: u32| format!("@media (max-width: {width}px) {{ p {{ font-size: {}px }} }}", width / 10);
    let sheet: String = (30..60).rev().map(|tens| rule(tens * 10)).collect();
    let page = document(&format!("<style>{sheet}{0}{0}</style><p>Hi</p>", rule(310)));
    let size = |width: f32| {
        let blocks = &page.in_window(Window { scheme: LIGHT, width: Px::new(width) }).blocks;
        blocks.iter().find_map(Block::text).and_then(|text| text.base().size).map(Px::get)
    };
    let mut sizes: Vec<Option<f32>> = (29..61).map(|tens| size(tens as f32 * 10.0 + 5.0)).collect();
    assert_eq!(sizes.last(), Some(&None), "a wide window's own");
    sizes.dedup();
    assert_eq!(sizes.len(), MAX_WIDTHS + 1);
    assert_eq!(size(305.0), Some(31.0), "the width most of its rules name");
}

#[test]
fn a_length_of_the_window_is_one_of_the_window_the_reading_is_for() {
    let page =
        document("<style>@media (max-width: 400px) { p { color: #111 } }</style><p style=\"font-size:10vw\">Hi</p>");
    let size = |width: f32| {
        let blocks = &page.in_window(Window { scheme: LIGHT, width: Px::new(width) }).blocks;
        blocks.iter().find_map(Block::text).and_then(|text| text.base().size).map(|size| size.get().round())
    };
    assert_eq!((size(400.0), size(f32::MAX)), (Some(40.0), Some(USUAL / 10.0)));
}
