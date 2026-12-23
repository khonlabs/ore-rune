//! A page's styles made as safe as its elements: its style sheets and `style` attributes, written
//! out again from what does nothing but style.
//!
//! A sheet keeps its style rules and its `@media` rules; any other at-rule is left out, as Ore's
//! own reading leaves it out (`@import` and `@font-face` would load, `@keyframes` would move). A
//! declaration is left out when its property binds behaviour to an element, when its value runs,
//! loads from elsewhere or fixes a box over the page, and when a browser could read it otherwise
//! than as written ([`is_plain`]). A picture a value draws (`url(…)`) is kept only where it draws
//! on the page ([`DRAWING`]) and at the address the page's pictures give it, the declaration left
//! out with any other.
//!
//! Set inside another message ([`For::Message`]), the rules reach only what the page's own element
//! holds, and a box stays where it stands: what would set it over the words written above the page
//! ([`moves`]) is left out, as Gmail leaves it out. They are otherwise kept as they are, for whatever
//! shows that message to answer.
//!
//! In a view ([`For::View`]) the page is laid out in the colour scheme Ore reads it in, whatever
//! the web view's own: an `@media` rule that asks for the scheme is answered here, its rules kept
//! bare in that scheme and left out in the other; one that asks for the scheme and a width too is
//! left out in both, as the view's width isn't known here. And it is laid out in a view as tall as
//! it is, which has no height of its own to size boxes by: a length in the view's height (`vh`,
//! `vmin`…) would grow with the page it sizes, so it is left out, as Ore's own reading leaves it
//! out.
//!
//! Every piece written is one a browser reads as this reader does: no escapes, no end of a
//! `<style>` element, strings closed on their line and brackets closed, and no braces, semicolons or
//! at-signs but those this writes. So a rule, and a declaration in it, ends where it is read to.

use std::ops::Range;

use ore_core::document::ColorScheme;

use super::super::css::{self, MAX_MEDIA_NESTING, Media, block_end, skip_at_rule, without_comments};
use super::Target;
use super::scoping::scoped;

/// What a page's styles are written for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::document) enum For<'a> {
    /// A web view of Ore's own, read in this colour scheme.
    View(ColorScheme),
    /// Another message, where an element of class `scope` stands for the page's `<html>` and the
    /// `<div>` in it for its `<body>`.
    Message { scope: &'a str },
}

/// Properties left out whatever their value: they bind behaviour to an element, or let its words
/// be changed in place.
const BOUND: &[&str] = &["behavior", "-moz-binding", "-webkit-user-modify", "user-modify"];

/// What a value may not hold: functions that run, or draw from elsewhere than a picture's address
/// (`image()`, `image-set()`, a `src()`, another element), and addresses that run.
const UNSAFE: &[&str] =
    &["expression(", "image(", "image-set(", "src(", "element(", "cross-fade(", "paint(", "javascript:", "vbscript:"];

/// Properties that draw a picture on the page (`url(…)`): behind a box, beside a list's items or
/// round a box. Any other drawing one (a pointer, a mask, a filter, generated content) could stand
/// for what is not the page's, so it is left out.
const DRAWING: &[&str] =
    &["background", "background-image", "list-style", "list-style-image", "border-image", "border-image-source"];

/// Properties that take a box out of where it stands.
const MOVING: &[&str] = &["position", "transform", "translate", "scale", "rotate", "offset", "offset-path", "zoom"];

/// Units of the view's height, or of whichever of its sides is the shorter or longer.
const VIEWPORT_HEIGHT: &[&str] = &[
    "vh", "svh", "lvh", "dvh", "vb", "svb", "lvb", "dvb", "vmin", "svmin", "lvmin", "dvmin", "vmax", "svmax", "lvmax",
    "dvmax",
];

/// The page's style sheet `text`, which applies where the query `applies` holds, or everywhere, made
/// safe as `target` reads it: its rules, one to a line.
pub(in crate::document) fn sheet<T: Target>(applies: Option<&str>, text: &str, target: &mut T) -> String {
    let mut out = String::new();
    let text = without_comments(text);
    match applies {
        Some(query) => media(query, &text, 0, target, &mut out),
        None => rules(&text, 0, target, &mut out),
    }
    out
}

/// A `style` attribute's declarations made safe, written as one: none when none is kept.
pub(in crate::document) fn declarations<T: Target>(style: &str, target: &mut T) -> String {
    let mut kept = Vec::new();
    for declaration in css::declarations(&without_comments(style)) {
        let Some(value) = value(&declaration.property, &declaration.value, target) else { continue };
        let important = if declaration.important { " !important" } else { "" };
        kept.push(format!("{}: {value}{important}", declaration.property));
    }
    kept.join("; ")
}

/// Writes the rules of `text`, inside `nesting` `@media` rules, to `out`.
fn rules<T: Target>(text: &str, nesting: usize, target: &mut T, out: &mut String) {
    let mut rest = text;
    loop {
        rest = rest.trim_start();
        if rest.is_empty() {
            break;
        }
        if rest.starts_with('@') {
            rest = at_rule(rest, nesting, target, out);
            continue;
        }
        let Some(open) = rest.find('{') else { break };
        let Some(close) = block_end(&rest[open..]) else { break };
        let (selectors, block) = (rest[..open].trim(), &rest[open + 1..open + close]);
        rest = &rest[open + close + 1..];
        if selectors.is_empty() || !is_plain(selectors) {
            continue;
        }
        let selectors = match target.styled_for() {
            For::View(_) => selectors.to_owned(),
            For::Message { scope } => scoped(selectors, scope),
        };
        let kept = declarations(block, target);
        if !kept.is_empty() && !selectors.is_empty() {
            out.push_str(&selectors);
            out.push_str(" { ");
            out.push_str(&kept);
            out.push_str(" }\n");
        }
    }
}

/// Writes the at-rule `text` starts with to `out` if it is an `@media` rule ([`media`]); leaves out
/// any other. What follows it.
fn at_rule<'t, T: Target>(text: &'t str, nesting: usize, target: &mut T, out: &mut String) -> &'t str {
    let name_end = text[1..].find(|c: char| !(c.is_ascii_alphanumeric() || c == '-')).map_or(text.len(), |n| n + 1);
    if !text[1..name_end].eq_ignore_ascii_case("media") || nesting >= MAX_MEDIA_NESTING {
        return skip_at_rule(text);
    }
    let after = &text[name_end..];
    let Some(open) = after.find(['{', ';']).filter(|&open| after[open..].starts_with('{')) else {
        return skip_at_rule(text);
    };
    let Some(close) = block_end(&after[open..]) else { return "" };
    media(after[..open].trim(), &after[open + 1..open + close], nesting, target, out);
    &after[open + close + 1..]
}

/// Writes the rules of `block`, inside `nesting` `@media` rules and one more of `query`, to `out`, in
/// that rule: in a view, with the query on the colour scheme answered.
fn media<T: Target>(query: &str, block: &str, nesting: usize, target: &mut T, out: &mut String) {
    if !is_plain(query) {
        return;
    }
    if let For::View(scheme) = target.styled_for()
        && query.to_ascii_lowercase().contains("prefers-color-scheme")
    {
        if Media::of(query).holds_at_any_width(scheme) {
            rules(block, nesting + 1, target, out);
        }
        return;
    }
    let mut inner = String::new();
    rules(block, nesting + 1, target, &mut inner);
    if !inner.is_empty() {
        out.push_str("@media ");
        out.push_str(query);
        out.push_str(" {\n");
        out.push_str(&inner);
        out.push_str("}\n");
    }
}

/// `value` of `property` made safe: `None` when the declaration is left out.
fn value<T: Target>(property: &str, value: &str, target: &mut T) -> Option<String> {
    if !is_property(property) || BOUND.contains(&property) {
        return None;
    }
    let lower = value.to_ascii_lowercase();
    if UNSAFE.iter().any(|unsafe_part| lower.contains(unsafe_part)) {
        return None;
    }
    // A box fixed over the page, or kept on it as it scrolls, could stand for what is round the
    // page rather than in it.
    if property == "position" && matches!(lower.trim(), "fixed" | "sticky") {
        return None;
    }
    if lower.contains("url(") && !DRAWING.contains(&property) {
        return None;
    }
    let left_out = match target.styled_for() {
        For::View(_) => sized_by_viewport_height(&lower),
        For::Message { .. } => moves(property, &lower),
    };
    if left_out {
        return None;
    }
    let value = with_addresses(value, &lower, target)?;
    is_plain(&value).then_some(value)
}

/// Whether `property`, given `lower`, a value in lowercase, takes a box out of where it stands, to
/// lie over what is round it: it is placed, moved or grown, or its margin is, or may be, less than
/// none.
fn moves(property: &str, lower: &str) -> bool {
    let bare = property.strip_prefix('-').and_then(|vendor| vendor.split_once('-')).map_or(property, |(_, bare)| bare);
    MOVING.contains(&bare) || bare.starts_with("margin") && lower.contains(['-', '('])
}

/// Whether `lower`, a value in lowercase, holds a length in the view's height ([`VIEWPORT_HEIGHT`]).
/// What a string or a picture's address holds is words, not lengths.
fn sized_by_viewport_height(lower: &str) -> bool {
    let bytes = lower.as_bytes();
    let mut at = 0;
    while let Some(&byte) = bytes.get(at) {
        at = match byte {
            b'"' | b'\'' => past(bytes, at + 1, byte),
            b'u' if bytes[at..].starts_with(b"url(") => past(bytes, at + 4, b')'),
            _ if starts_number(bytes, at) => {
                let number_end = at + bytes[at..].iter().take_while(|b| b.is_ascii_digit() || **b == b'.').count();
                let unit_end = number_end + bytes[number_end..].iter().take_while(|b| b.is_ascii_lowercase()).count();
                if VIEWPORT_HEIGHT.contains(&&lower[number_end..unit_end]) {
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

/// `value`, whose lowercase is `lower`, with each picture it draws (`url(…)`) at the address the
/// target gives it: `None` when one has none, or the value doesn't read plainly round
/// them, and then no picture of it is named.
fn with_addresses<T: Target>(value: &str, lower: &str, target: &mut T) -> Option<String> {
    let mut drawn = Vec::new();
    let mut at = 0;
    while let Some(found) = lower[at..].find("url(") {
        let start = at + found;
        let (written, length) = url_argument(&value[start + 4..])?;
        at = start + 4 + length;
        drawn.push((start..at, written));
    }
    if drawn.is_empty() {
        return Some(value.to_owned());
    }
    if !is_plain(&with_urls(value, &drawn, std::iter::repeat(""))) {
        return None;
    }
    let addresses = target.addresses(&drawn.iter().map(|(_, written)| *written).collect::<Vec<_>>())?;
    Some(with_urls(value, &drawn, addresses.iter().map(String::as_str)))
}

/// `value` with each of its pictures' `url(…)` at `spans` written `url("…")` round the next of
/// `addresses`.
fn with_urls<'a>(value: &str, spans: &[(Range<usize>, &str)], addresses: impl Iterator<Item = &'a str>) -> String {
    let mut out = String::with_capacity(value.len());
    let mut at = 0;
    for ((span, _), address) in spans.iter().zip(addresses) {
        out.push_str(&value[at..span.start]);
        out.push_str("url(\"");
        out.push_str(address);
        out.push_str("\")");
        at = span.end;
    }
    out.push_str(&value[at..]);
    out
}

/// Whether `property` is a property's name, or a custom property's (`--*`).
fn is_property(property: &str) -> bool {
    let custom = property.starts_with("--");
    let name = property.strip_prefix("--").or_else(|| property.strip_prefix('-')).unwrap_or(property);
    !name.is_empty()
        && (custom || name.starts_with(|c: char| c.is_ascii_lowercase()))
        && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

/// The address a `url(` is given, from what follows it, and how long that is with its `)`; `None`
/// for one that doesn't close or would read otherwise to a browser.
fn url_argument(after: &str) -> Option<(&str, usize)> {
    let inside = after.trim_start();
    let skipped = after.len() - inside.len();
    let (written, length) = match inside.chars().next()? {
        quote @ ('"' | '\'') => {
            let end = inside[1..].find(quote)? + 1;
            let closing = inside[end + 1..].trim_start();
            if !closing.starts_with(')') {
                return None;
            }
            (inside[1..end].trim(), inside.len() - closing.len() + 1)
        }
        _ => {
            let end = inside.find(')')?;
            (inside[..end].trim_end(), end + 1)
        }
    };
    let plain = !written.contains(['"', '\'', '(', ')', '\\', '\n', '\r']);
    plain.then_some((written, skipped + length))
}

/// Whether `text` reads as the same tokens to a browser as to this reader: no escapes and no `<`
/// (which could end the `<style>` it is written in), no braces, semicolons or at-signs outside its
/// strings, its strings closed on their line and its brackets closed in turn.
fn is_plain(text: &str) -> bool {
    let mut quote = None;
    let mut open = Vec::new();
    for c in text.chars() {
        if c == '\\' || c == '<' || (c.is_control() && (quote.is_some() || !c.is_ascii_whitespace())) {
            return false;
        }
        match quote {
            Some(started) if c == started => quote = None,
            Some(_) => {}
            None => match c {
                '"' | '\'' => quote = Some(c),
                '(' => open.push(')'),
                '[' => open.push(']'),
                ')' | ']' if open.pop() != Some(c) => return false,
                '{' | '}' | ';' | '@' => return false,
                _ => {}
            },
        }
    }
    quote.is_none() && open.is_empty()
}
