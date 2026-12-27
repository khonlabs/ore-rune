//! The page a web view is given: a message's page made safe ([`Original`]), under Ore's own
//! styles, in standards mode as Gmail lays mail out.
//!
//! Ore's styles are in a cascade layer of their own, so they are what a browser's own would be:
//! the page's styles win over each of them, and over none that is `!important`. Those set what
//! the page leaves to the reader (its paper, ink and typeface), how what Ore trims shows, and the few
//! things that keep it what the reader shows: the colour scheme Ore reads it in, whatever the page asks
//! for; a page as tall as what it holds, which the view is then sized to, never one sized by the view's
//! height; and a page wider than its view scrolling across, never up and down.

use std::sync::Arc;

use ore_core::document::{Color, ColorScheme};
use ore_mime::document::Original;

/// The typeface a page is set in where it names none: the system's.
const FONTS: &str = r#"-apple-system, system-ui, "Segoe UI", sans-serif"#;

/// How Ore shows what a page leaves to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Look {
    /// The colour scheme Ore reads the page in: the one its styles were answered in.
    pub scheme: ColorScheme,
    /// What the page is written on where it paints nothing behind itself.
    pub paper: Color,
    /// Its words' colour where it sets none.
    pub ink: Color,
}

/// Names a page among all that are made: no two have the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PageId(pub u64);

/// A page ready for a web view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    id: PageId,
    html: Arc<str>,
    paper: Color,
}

impl Page {
    /// `original` shown in `look`, as the page `id`.
    pub fn new(id: PageId, original: &Original, look: &Look) -> Self {
        let Original { styles, root, body, .. } = original;
        let base = base(look);
        let mut html = String::with_capacity(base.len() + styles.len() + root.len() + body.len() + 128);
        html.push_str("<!DOCTYPE html>\n<html");
        html.push_str(root);
        html.push_str("><head><meta charset=\"utf-8\">\n");
        for styles in [&base, styles] {
            if !styles.is_empty() {
                html.push_str("<style>\n");
                html.push_str(styles);
                html.push_str("</style>\n");
            }
        }
        html.push_str("</head>\n");
        html.push_str(body);
        html.push_str("\n</html>\n");
        Self { id, html: html.into(), paper: look.paper }
    }

    pub fn id(&self) -> PageId {
        self.id
    }

    /// The page's document, as the web view is given it.
    pub fn html(&self) -> &str {
        &self.html
    }

    /// What the view shows before the page is laid out, and round it.
    pub fn paper(&self) -> Color {
        self.paper
    }
}

/// Ore's styles under the page's, in `look`. Ore's script says what a page is: `data-ore-bare` of one that
/// paints nothing behind itself, and `data-ore-gives` of one wider than its view that gives way to it, each
/// box with a word too long to keep whole there marked `data-ore-breaks`. `.ore-trimmed` holds what Ore
/// trims, under three dots on a pill as quiet as the one it draws.
fn base(look: &Look) -> String {
    let scheme = match look.scheme {
        ColorScheme::Light => "light",
        ColorScheme::Dark => "dark",
    };
    let (paper, ink) = (css(look.paper), css(look.ink));
    format!(
        "@layer ore {{\n\
         :root {{ color: {ink}; font-family: {FONTS}; -webkit-text-size-adjust: none; text-size-adjust: none }}\n\
         :root[data-ore-bare] {{ background: {paper} }}\n\
         :root {{ color-scheme: {scheme} !important; height: auto !important; min-height: 0 !important; \
         max-height: none !important; overflow-x: auto !important; overflow-y: hidden !important; \
         scrollbar-width: thin; scrollbar-color: color-mix(in srgb, {ink} 40%, transparent) transparent }}\n\
         body {{ position: relative }}\n\
         [data-ore-gives] * {{ text-wrap-mode: wrap !important }}\n\
         [data-ore-gives] [data-ore-breaks] {{ min-width: var(--ore-kept) !important }}\n\
         [data-ore-gives] :is([data-ore-breaks], [data-ore-breaks] *) {{ overflow-wrap: anywhere !important }}\n\
         .ore-trimmed > summary {{ display: table; margin: 8px 0; padding: 0 8px; border-radius: 6px; \
         font: 10px/16px {FONTS}; letter-spacing: 1px; color: {ink}; opacity: 0.6; \
         background: color-mix(in srgb, {ink} 12%, transparent); cursor: default; user-select: none }}\n\
         .ore-trimmed > summary:hover {{ opacity: 1 }}\n\
         }}\n"
    )
}

/// `color` as CSS writes it.
fn css(color: Color) -> String {
    format!("#{:02x}{:02x}{:02x}{:02x}", color.r, color.g, color.b, color.a)
}

#[cfg(test)]
mod tests;
