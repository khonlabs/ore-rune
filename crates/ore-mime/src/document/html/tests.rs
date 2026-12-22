//! The colour schemes a page reads in, and its reading in each.

use ore_core::document::{Block, Color, ColorScheme, ImageSource};

use super::*;

const LIGHT: ColorScheme = ColorScheme::Light;
const DARK: ColorScheme = ColorScheme::Dark;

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
    let light = document.in_window(LIGHT);
    assert_eq!(light.color_scheme(), Some(LIGHT));
    assert_eq!((fill(&light.blocks), ink(&light.blocks)), (Some(Color::WHITE), Some(Color::rgb(0x3c, 0x40, 0x43))));
    let dark = document.in_window(DARK);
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
    assert_eq!(document.in_window(DARK), &document, "one reading");
    assert_eq!(document.color_scheme(), Some(LIGHT), "its colours on white");
    assert_eq!(fill(&document.blocks), Some(Color::WHITE));
    let plain =
        super::document("<p>Thanks</p><style>@media (prefers-color-scheme: dark) { p { color: #fff } }</style>");
    assert_eq!(plain.color_scheme(), None, "words alone take the reader's colours");
}

#[test]
fn the_root_elements_color_scheme_says_it_too_and_before_the_meta() {
    let styled = |sheet: &str| document(&format!("<style>{sheet}</style><p class=\"x\">Hi</p>"));
    for sheet in [":root { color-scheme: light dark }", "html { supported-color-schemes: light dark }"] {
        assert_eq!(styled(sheet).in_window(DARK).color_scheme(), Some(DARK), "{sheet}");
    }
    let root = document(
        "<html style=\"color-scheme: light\"><meta name=\"color-scheme\" content=\"light dark\"><p>Hi</p></html>",
    );
    assert_eq!(root.in_window(DARK).color_scheme(), Some(LIGHT), "the root's own word wins");
    let normal =
        document("<html style=\"color-scheme: normal\"><meta name=\"color-scheme\" content=\"dark\">Hi</html>");
    assert_eq!(normal.color_scheme(), Some(DARK), "a root saying normal leaves it to the meta");
    let body = styled("body { color-scheme: light dark }");
    assert_eq!(body.in_window(DARK).color_scheme(), None, "only the root speaks for the page");
}

#[test]
fn a_page_reading_in_one_scheme_is_read_in_it_by_any_window() {
    let dark = document(
        "<meta name=\"color-scheme\" content=\"only dark\">\
         <style>p { color: #111 } @media (prefers-color-scheme: dark) { p { color: #eee } }</style><p>Hi</p>",
    );
    assert_eq!(dark.in_window(LIGHT), &dark, "one reading");
    assert_eq!(dark.color_scheme(), Some(DARK));
    assert_eq!(ink(&dark.blocks), Some(Color::rgb(0xee, 0xee, 0xee)), "with its styles for the dark");
    let light = document("<meta name=\"color-scheme\" content=\"light\"><p>Hi</p>");
    assert_eq!(light.in_window(DARK).color_scheme(), Some(LIGHT), "on white, though it sets no colour");
}

#[test]
fn the_first_meta_that_reads_says_it() {
    let page = |metas: &str| document(&format!("{metas}<p>Hi</p>")).in_window(DARK).color_scheme();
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
    assert_eq!(document.in_window(DARK).sources(), sources);
    let shown = |scheme| {
        let images = document.in_window(scheme).images();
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
    assert_eq!(ink(&page.in_window(LIGHT).blocks), Some(Color::rgb(0x11, 0x11, 0x11)));
    assert_eq!(ink(&page.in_window(DARK).blocks), Some(Color::rgb(0xee, 0xee, 0xee)));
}
