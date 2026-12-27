use ore_core::document::{Color, ColorScheme};
use ore_mime::document::original;

use super::*;

const LIGHT: Look = Look { scheme: ColorScheme::Light, paper: Color::WHITE, ink: Color::rgb(0x22, 0x22, 0x22) };

fn page(html: &str, look: &Look) -> Page {
    let id = PageId(1);
    Page::new(id, &original(html, look.scheme, &[], |picture| crate::picture_address(id, picture)), look)
}

#[test]
fn the_page_is_laid_out_in_standards_mode_under_ores_styles_then_its_own() {
    let page = page(
        r##"<html lang="th"><style>p { color: #333 }</style><body bgcolor="#eee"><p>Hi</p></body></html>"##,
        &LIGHT,
    );
    let html = page.html();
    assert!(html.starts_with("<!DOCTYPE html>\n<html lang=\"th\"><head><meta charset=\"utf-8\">"), "{html}");
    let ore = html.find("@layer ore {").expect("Ore's styles");
    let own = html.find("p { color: #333 }").expect("the page's styles");
    let body = html.find(r##"<body bgcolor="#eee"><p>Hi</p></body>"##).expect("the page's body");
    assert!(ore < own && own < body, "{html}");
    assert!(html.ends_with("</body>\n</html>\n"), "{html}");
    assert_eq!(html.matches("<style>").count(), 2, "{html}");
    assert_eq!(page.paper(), Color::WHITE);
}

#[test]
fn a_page_without_styles_has_only_ores() {
    let html = page("<p>Hi</p>", &LIGHT).html().to_owned();
    assert_eq!(html.matches("<style>").count(), 1, "{html}");
    assert!(html.contains("<body><p>Hi</p></body>"), "{html}");
}

#[test]
fn ores_styles_fill_what_the_page_leaves_and_hold_what_the_reader_shows() {
    let html = page("<p>Hi</p>", &LIGHT).html().to_owned();
    for left in [
        ":root[data-ore-bare] { background: #ffffffff }",
        "color: #222222ff",
        r#"font-family: -apple-system, system-ui, "Segoe UI", sans-serif"#,
    ] {
        assert!(html.contains(left), "{left} in {html}");
    }
    for held in [
        "color-scheme: light !important",
        "height: auto !important",
        "min-height: 0 !important",
        "max-height: none !important",
        "overflow-x: auto !important",
        "overflow-y: hidden !important",
    ] {
        assert!(html.contains(held), "{held} in {html}");
    }
}

#[test]
fn only_a_page_that_gives_way_has_its_lines_wrap_and_its_long_words_break() {
    let html = page("<p>Hi</p>", &LIGHT).html().to_owned();
    for given in [
        "[data-ore-gives] * { text-wrap-mode: wrap !important }",
        "[data-ore-gives] [data-ore-breaks] { min-width: var(--ore-kept) !important }",
        "[data-ore-gives] :is([data-ore-breaks], [data-ore-breaks] *) { overflow-wrap: anywhere !important }",
    ] {
        assert!(html.contains(given), "{given} in {html}");
    }
}

#[test]
fn a_dark_reading_is_laid_out_dark_on_its_paper() {
    let paper = Color::rgb(0x1c, 0x1c, 0x1e);
    let look = Look { scheme: ColorScheme::Dark, paper, ink: Color::rgba(0xee, 0xee, 0xee, 0xf0) };
    let page = page(
        "<style>p { color: #111 } @media (prefers-color-scheme: dark) { p { color: #eee } }</style><p>Hi</p>",
        &look,
    );
    let html = page.html();
    for dark in ["color-scheme: dark !important", "background: #1c1c1eff", "color: #eeeeeef0", "p { color: #eee }"] {
        assert!(html.contains(dark), "{dark} in {html}");
    }
    assert!(!html.contains("prefers-color-scheme"), "the page's scheme answered before: {html}");
    assert_eq!(page.paper(), paper);
}
