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
//! Every piece written is one a browser reads as this reader does: no escapes, no end of a
//! `<style>` element, strings closed on their line and brackets closed, and no braces, semicolons or
//! at-signs but those this writes. So a rule, and a declaration in it, ends where it is read to.

use std::ops::Range;

use ore_core::document::SourceId;

use super::super::css::{self, MAX_MEDIA_NESTING, block_end, skip_at_rule, without_comments};
use super::Pictures;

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

/// The page's style sheet `text` made safe: its rules, one to a line.
pub(super) fn sheet<F: Fn(SourceId) -> String>(text: &str, pictures: &mut Pictures<F>) -> String {
    let mut out = String::new();
    rules(&without_comments(text), 0, pictures, &mut out);
    out
}

/// A `style` attribute's declarations made safe, written as one: none when none is kept.
pub(super) fn declarations<F: Fn(SourceId) -> String>(style: &str, pictures: &mut Pictures<F>) -> String {
    let mut kept = Vec::new();
    for declaration in css::declarations(&without_comments(style)) {
        let Some(value) = value(&declaration.property, &declaration.value, pictures) else { continue };
        let important = if declaration.important { " !important" } else { "" };
        kept.push(format!("{}: {value}{important}", declaration.property));
    }
    kept.join("; ")
}

/// Writes the rules of `text`, inside `nesting` `@media` rules, to `out`.
fn rules<F: Fn(SourceId) -> String>(text: &str, nesting: usize, pictures: &mut Pictures<F>, out: &mut String) {
    let mut rest = text;
    loop {
        rest = rest.trim_start();
        if rest.is_empty() {
            break;
        }
        if rest.starts_with('@') {
            rest = at_rule(rest, nesting, pictures, out);
            continue;
        }
        let Some(open) = rest.find('{') else { break };
        let Some(close) = block_end(&rest[open..]) else { break };
        let (selectors, block) = (rest[..open].trim(), &rest[open + 1..open + close]);
        rest = &rest[open + close + 1..];
        if selectors.is_empty() || !is_plain(selectors) {
            continue;
        }
        let kept = declarations(block, pictures);
        if !kept.is_empty() {
            out.push_str(selectors);
            out.push_str(" { ");
            out.push_str(&kept);
            out.push_str(" }\n");
        }
    }
}

/// Writes the at-rule `text` starts with to `out` if it is an `@media` rule, with its rules made
/// safe; leaves out any other. What follows it.
fn at_rule<'t, F: Fn(SourceId) -> String>(
    text: &'t str,
    nesting: usize,
    pictures: &mut Pictures<F>,
    out: &mut String,
) -> &'t str {
    let name_end = text[1..].find(|c: char| !(c.is_ascii_alphanumeric() || c == '-')).map_or(text.len(), |n| n + 1);
    if !text[1..name_end].eq_ignore_ascii_case("media") || nesting >= MAX_MEDIA_NESTING {
        return skip_at_rule(text);
    }
    let after = &text[name_end..];
    let Some(open) = after.find(['{', ';']).filter(|&open| after[open..].starts_with('{')) else {
        return skip_at_rule(text);
    };
    let Some(close) = block_end(&after[open..]) else { return "" };
    let query = after[..open].trim();
    if !is_plain(query) {
        return &after[open + close + 1..];
    }
    let mut inner = String::new();
    rules(&after[open + 1..open + close], nesting + 1, pictures, &mut inner);
    if !inner.is_empty() {
        out.push_str("@media ");
        out.push_str(query);
        out.push_str(" {\n");
        out.push_str(&inner);
        out.push_str("}\n");
    }
    &after[open + close + 1..]
}

/// `value` of `property` made safe: `None` when the declaration is left out.
fn value<F: Fn(SourceId) -> String>(property: &str, value: &str, pictures: &mut Pictures<F>) -> Option<String> {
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
    let value = with_addresses(value, &lower, pictures)?;
    is_plain(&value).then_some(value)
}

/// `value`, whose lowercase is `lower`, with each picture it draws (`url(…)`) at the address the
/// page's pictures give it: `None` when one has none, or the value doesn't read plainly round
/// them, and then no picture of it is named.
fn with_addresses<F: Fn(SourceId) -> String>(value: &str, lower: &str, pictures: &mut Pictures<F>) -> Option<String> {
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
    let addresses = pictures.addresses(&drawn.iter().map(|(_, written)| *written).collect::<Vec<_>>())?;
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
