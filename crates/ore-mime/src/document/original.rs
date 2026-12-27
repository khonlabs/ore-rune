//! A message's page as its sender laid it out, made safe for a web view of Ore's own to show
//! ([`original`]).
//!
//! The page is written out again from what is known to do nothing but show ([`safe`](super::safe)). A
//! link is kept only to a web, mail or phone address ([`Href`]), and a picture only from where the
//! reader loads pictures ([`ImageSource`]): each is named by its place among the page's sources, at
//! the address the caller gives that place, so the page reaches nothing but what the caller serves it.
//!
//! It is read as Ore's own drawing reads it: its `@media` rules are answered as [`Media`] answers them,
//! in the colour scheme and on the display Ore reads the page in, all but how wide its room is, which
//! is left to the web view. And as the web view is as tall as the page, it has no height of its own to
//! size boxes by: a length in it (`vh`, `vmin`…) would grow with the page it sizes, so it is left out.
//!
//! The conversation a reply quotes is trimmed ([`history::trim`]), as it is where Ore draws one.

use std::collections::HashMap;

use ore_core::document::{ColorScheme, Href, ImageSource, Px, SourceId};

use super::MAX_IMAGES;
use super::css::{Media, just_under};
use super::history;
use super::html::image_source;
use super::safe::{Applies, Element, Target, push_attributes, written};
use super::tree::{DOCUMENT, Tag, Tree};

/// A message's page made safe for a web view: [`Original::styles`] in a `<style>` in its head, then
/// [`Original::body`], in an `<html>` with [`Original::root`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Original {
    /// The page's style sheets, safe to set in a `<style>` element.
    pub styles: String,
    /// The attributes of its `<html>`, each after a space.
    pub root: String,
    /// Its `<body>` element and what it holds.
    pub body: String,
    /// Where its pictures come from, each once, its sources: the place of one is the [`SourceId`]
    /// its address was given for.
    pub sources: Vec<ImageSource>,
}

/// The page `html` as its sender laid it out, made safe, read in `scheme`: the colour scheme Ore
/// reads it in ([`Document::in_window`](ore_core::Document::in_window)). Its pictures are named on from
/// `sources`, those of the page's [`Document`](ore_core::Document), so a picture has the same id in
/// both; each is at the address `address` gives its id.
pub fn original(
    html: &str,
    scheme: ColorScheme,
    sources: &[ImageSource],
    address: impl Fn(SourceId) -> String,
) -> Original {
    let mut tree = Tree::parse(html);
    history::trim(&mut tree);
    let mut view = View::new(scheme, sources.to_vec(), address);
    let (sheets, mut body) = written(&tree, DOCUMENT, &mut view);
    if body.is_empty() {
        body.push_str("<body></body>");
    }
    let mut root = String::new();
    if let Some((tag, _)) = tree.elements("html").next() {
        push_attributes(&mut root, "html", tag, &mut view);
    }
    Original { styles: sheets.concat(), root, body, sources: view.sources }
}

/// A web view of Ore's own, reading the page in `scheme`. Its pictures come from `sources`, each
/// once, by its place, at the address the caller gives the place.
struct View<F> {
    scheme: ColorScheme,
    sources: Vec<ImageSource>,
    ids: HashMap<ImageSource, SourceId>,
    address: F,
}

impl<F: Fn(SourceId) -> String> View<F> {
    fn new(scheme: ColorScheme, sources: Vec<ImageSource>, address: F) -> Self {
        let ids = sources.iter().cloned().zip((0..).map(SourceId)).collect();
        Self { scheme, sources, ids, address }
    }
}

impl<F: Fn(SourceId) -> String> Target for View<F> {
    fn element(&self, tag: &Tag) -> Element {
        match tag.name.as_str() {
            "body" => Element::Kept("body"),
            name => Element::of(name),
        }
    }

    fn link(&self, written: &str) -> Option<String> {
        Href::parse(written).map(|href| href.as_str().to_owned())
    }

    /// None for a picture the reader doesn't load, or one past the most a page does.
    fn address(&mut self, written: &str) -> Option<String> {
        let source = image_source(written)?;
        let id = match self.ids.get(&source) {
            Some(id) => *id,
            None if self.sources.len() >= MAX_IMAGES => return None,
            None => {
                let id = SourceId(self.sources.len() as u32);
                self.sources.push(source.clone());
                self.ids.insert(source, id);
                id
            }
        };
        Some((self.address)(id))
    }

    fn selectors(&self, selectors: &str) -> String {
        selectors.to_owned()
    }

    fn media(&self, query: &str) -> Applies {
        match Media::of(query).ranges(self.scheme).as_slice() {
            [] => Applies::Nowhere,
            [(Px::ZERO, None)] => Applies::Everywhere,
            ranges => Applies::Where(ranges.iter().map(|&range| widths(range)).collect::<Vec<_>>().join(", ")),
        }
    }

    fn leaves_out(&self, _property: &str, lower: &str) -> bool {
        sized_by_height(lower)
    }
}

/// The media query that holds in a window from `from` wide up to `to`.
fn widths((from, to): (Px, Option<Px>)) -> String {
    let least = (from != Px::ZERO).then(|| format!("(min-width: {}px)", from.get()));
    let most = to.map(|to| format!("(max-width: {}px)", just_under(to).get()));
    least.into_iter().chain(most).collect::<Vec<_>>().join(" and ")
}

/// Units of the view's height, or of whichever of its sides is the shorter or longer.
const HEIGHT_UNITS: &[&str] = &[
    "vh", "svh", "lvh", "dvh", "vb", "svb", "lvb", "dvb", "vmin", "svmin", "lvmin", "dvmin", "vmax", "svmax", "lvmax",
    "dvmax",
];

/// Whether `lower`, a value in lowercase, holds a length in the view's height ([`HEIGHT_UNITS`]).
/// What a string or a picture's address holds is words, not lengths.
fn sized_by_height(lower: &str) -> bool {
    let bytes = lower.as_bytes();
    let mut at = 0;
    while let Some(&byte) = bytes.get(at) {
        at = match byte {
            b'"' | b'\'' => past(bytes, at + 1, byte),
            b'u' if bytes[at..].starts_with(b"url(") => past(bytes, at + 4, b')'),
            _ if starts_number(bytes, at) => {
                let number_end = at + bytes[at..].iter().take_while(|b| b.is_ascii_digit() || **b == b'.').count();
                let unit_end = number_end + bytes[number_end..].iter().take_while(|b| b.is_ascii_lowercase()).count();
                if HEIGHT_UNITS.contains(&&lower[number_end..unit_end]) {
                    return true;
                }
                unit_end
            }
            _ => at + 1,
        };
    }
    false
}

/// Whether a number starts at `at` in `bytes`: a digit, or a point before one, that doesn't go on
/// a word, a colour (`#1fa`) or another number.
fn starts_number(bytes: &[u8], at: usize) -> bool {
    let digit = |at: usize| bytes.get(at).is_some_and(u8::is_ascii_digit);
    let goes_on = at
        .checked_sub(1)
        .is_some_and(|before| bytes[before].is_ascii_alphanumeric() || matches!(bytes[before], b'_' | b'#' | b'.'));
    (digit(at) || bytes[at] == b'.' && digit(at + 1)) && !goes_on
}

/// Where `bytes` go on past the first `end` from `from`: their end when there's none.
fn past(bytes: &[u8], from: usize, end: u8) -> usize {
    bytes[from.min(bytes.len())..].iter().position(|&b| b == end).map_or(bytes.len(), |n| from + n + 1)
}

#[cfg(test)]
mod tests;
