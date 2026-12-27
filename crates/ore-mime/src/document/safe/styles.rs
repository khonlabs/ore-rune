//! A page's styles made as safe as its elements: its style sheets and `style` attributes, written
//! out again from what does nothing but style.
//!
//! A sheet keeps its style rules, and its `@media`, `@supports` and `@layer` rules with those in them;
//! any other at-rule is left out, as Ore's own reading leaves it out (`@import` and `@font-face` would load, `@keyframes` would move). A
//! declaration is left out when its property binds behaviour to an element, when its value runs or
//! loads from elsewhere, and when a browser could read it otherwise than as written ([`is_plain`]).
//! A picture a value draws (`url(…)`) is kept only where it draws on the page ([`DRAWING`]) and at
//! the address the message gives it, the declaration left out with one it has none for.
//!
//! What the page is written for says the rest ([`Target`]): what its selectors reach, where its
//! `@media` rules apply, and which values it can't answer as they are meant.
//!
//! Every piece written is one a browser reads as this reader does: no escapes but those of a name in a
//! selector ([`ESCAPED`]), no end of a `<style>` element, strings closed on their line and brackets
//! closed, and no braces, semicolons or at-signs but those this writes. So a rule, and a declaration
//! in it, ends where it is read to.

use std::borrow::Cow;

use super::super::css::{self, MAX_MEDIA_NESTING, at_rule_parts, block_end, skip_at_rule, without_comments};
use super::{Applies, Target};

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

/// The characters a selector's name may escape: those a page's own classes are named with
/// (`.sm\:w-full`, `.w-1\/2`), none of which ends a rule, a string or a list for a reader that passes
/// its escape over.
const ESCAPED: &[char] = &[':', '/', '.', '%', '#', '!', '&', '*', '+', '=', '~', '$', '^', '|', '>'];

/// The page's style sheet `text`, which applies where the query `applies` holds, or everywhere, made
/// safe as `target` reads it: its rules, one to a line.
pub(super) fn sheet<T: Target>(applies: Option<&str>, text: &str, target: &mut T) -> String {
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
        if selectors.is_empty() || !is_plain(&without_escapes(selectors)) {
            continue;
        }
        let selectors = target.selectors(selectors);
        let kept = declarations(block, target);
        if !kept.is_empty() && !selectors.is_empty() {
            out.push_str(&selectors);
            out.push_str(" { ");
            out.push_str(&kept);
            out.push_str(" }\n");
        }
    }
}

/// Writes the at-rule `text` starts with to `out` if it is an `@media` rule ([`media`]) or one that
/// holds rules as `@media` does; leaves out any other. What follows it.
fn at_rule<'t, T: Target>(text: &'t str, nesting: usize, target: &mut T, out: &mut String) -> &'t str {
    let Some((name, prelude, block)) = at_rule_parts(text).filter(|_| nesting < MAX_MEDIA_NESTING) else {
        return skip_at_rule(text);
    };
    let Some(close) = block_end(block) else { return "" };
    let (prelude, inside) = (prelude.trim(), &block[1..close]);
    match name.to_ascii_lowercase().as_str() {
        "media" => media(prelude, inside, nesting, target, out),
        "supports" => group("@supports", prelude, inside, nesting, target, out),
        // Its rules as they are written: what a page layers is its own styles, under none of anyone's.
        "layer" => rules(inside, nesting + 1, target, out),
        _ => return skip_at_rule(text),
    }
    &block[close + 1..]
}

/// Writes the rules of `block`, inside `nesting` `@media` rules and one more of `query`, to `out`, in
/// that rule where `target` doesn't answer it.
fn media<T: Target>(query: &str, block: &str, nesting: usize, target: &mut T, out: &mut String) {
    if !is_plain(query) {
        return;
    }
    match target.media(query) {
        Applies::Everywhere => rules(block, nesting + 1, target, out),
        Applies::Nowhere => {}
        Applies::Where(query) => group("@media", &query, block, nesting, target, out),
    }
}

/// Writes the rules of `block`, inside `nesting` at-rules and one more, `name` with `prelude`, to `out`
/// in that rule.
fn group<T: Target>(name: &str, prelude: &str, block: &str, nesting: usize, target: &mut T, out: &mut String) {
    if !is_plain(prelude) {
        return;
    }
    let mut inner = String::new();
    rules(block, nesting + 1, target, &mut inner);
    if !inner.is_empty() {
        out.push_str(name);
        out.push(' ');
        out.push_str(prelude);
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
    if lower.contains("url(") && !DRAWING.contains(&property) || target.leaves_out(property, &lower) {
        return None;
    }
    let value = with_addresses(value, &lower, target)?;
    is_plain(&value).then_some(value)
}

/// `value`, whose lowercase is `lower`, with each picture it draws (`url(…)`) at the address
/// `target` gives it: `None` when one has none.
fn with_addresses<T: Target>(value: &str, lower: &str, target: &mut T) -> Option<String> {
    let mut out = String::with_capacity(value.len());
    let mut at = 0;
    while let Some(found) = lower[at..].find("url(") {
        let after = at + found + 4;
        let (written, length) = url_argument(&value[after..])?;
        out.push_str(&value[at..at + found]);
        out.push_str("url(\"");
        out.push_str(&target.address(written)?);
        out.push_str("\")");
        at = after + length;
    }
    out.push_str(&value[at..]);
    Some(out)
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

/// `selectors` without the escapes a name in them may have ([`ESCAPED`]), each with what it escapes.
fn without_escapes(selectors: &str) -> Cow<'_, str> {
    if !selectors.contains('\\') {
        return Cow::Borrowed(selectors);
    }
    let mut out = String::with_capacity(selectors.len());
    let mut rest = selectors;
    while let Some(at) = rest.find('\\') {
        out.push_str(&rest[..at]);
        let escaped = rest[at + 1..].chars().next().filter(|c| ESCAPED.contains(c));
        // Any other is left in, for `is_plain` to refuse.
        out.push_str(if escaped.is_some() { "_" } else { "\\" });
        rest = &rest[at + 1 + escaped.map_or(0, char::len_utf8)..];
    }
    out.push_str(rest);
    Cow::Owned(out)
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
