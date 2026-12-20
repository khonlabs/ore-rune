//! The page a web view is given: a message's page made safe ([`Original`]), under Ore's own
//! styles, in standards mode as Gmail lays mail out.
//!
//! Ore's styles are in a cascade layer of their own, so they are what a browser's own would be:
//! the page's styles win over each of them, and over none that is `!important`. Those set what
//! the page leaves to the reader (its paper, ink and type) and the few things that keep it what
//! the reader shows: the colour scheme Ore reads it in, whatever the page asks for; a page as tall
//! as what it holds, which the view is then sized to, never one sized by the view's height; and a
//! page wider than its view scrolling across, never up and down.

use ore_core::document::{Color, ColorScheme};
use ore_mime::document::Original;

/// The type a page is set in where it names none: the system's.
const FONTS: &str = r#"-apple-system, system-ui, "Segoe UI", sans-serif"#;

/// The text size used for one that can't be read, in CSS pixels.
const TEXT_SIZE: f32 = 14.0;

/// How Ore shows what a page leaves to it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// The colour scheme Ore reads the page in: the one its styles were answered in.
    pub scheme: ColorScheme,
    /// What the page is written on where it sets nothing.
    pub paper: Color,
    /// Its words' colour where it sets none.
    pub ink: Color,
    /// Its words' size where it sets none, in CSS pixels at a zoom of one.
    pub text_size: f32,
}

/// A page ready for a web view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    html: String,
    paper: Color,
}

impl Page {
    /// `original` shown in `look`.
    pub fn new(original: &Original, look: &Look) -> Self {
        let mut html = String::with_capacity(original.styles.len() + original.body.len() + 1024);
        html.push_str("<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\">\n<style>\n");
        html.push_str(&base(look));
        html.push_str("</style>\n");
        if !original.styles.is_empty() {
            html.push_str("<style>\n");
            html.push_str(&original.styles);
            html.push_str("</style>\n");
        }
        html.push_str("</head>\n");
        html.push_str(&original.body);
        html.push_str("\n</html>\n");
        Self { html, paper: look.paper }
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

/// Ore's styles under the page's, in `look`.
fn base(look: &Look) -> String {
    let scheme = match look.scheme {
        ColorScheme::Light => "light",
        ColorScheme::Dark => "dark",
    };
    let size = if look.text_size.is_finite() && look.text_size > 0.0 { look.text_size.min(100.0) } else { TEXT_SIZE };
    let (paper, ink) = (css(look.paper), css(look.ink));
    format!(
        "@layer ore {{\n\
         :root {{ background: {paper}; color: {ink}; font-family: {FONTS}; font-size: {size}px; \
         -webkit-text-size-adjust: none; text-size-adjust: none }}\n\
         :root {{ color-scheme: {scheme} !important; height: auto !important; min-height: 0 !important; \
         max-height: none !important; overflow-x: auto !important; overflow-y: hidden !important }}\n\
         body {{ margin: 0 }}\n\
         }}\n"
    )
}

/// `color` as CSS writes it.
fn css(color: Color) -> String {
    format!("#{:02x}{:02x}{:02x}{:02x}", color.r, color.g, color.b, color.a)
}

#[cfg(test)]
mod tests;
