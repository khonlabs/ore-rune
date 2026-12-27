//! What an element's styles declare: from its `style` attribute and the page's style sheets, in
//! the order CSS applies them. What is kept is what lays a message's page out and shows it: what
//! hides, how boxes take room and where they stand, what is painted on them, how text is set, and
//! the colour schemes and widths the page tells apart. What would run, load fonts, animate or reach
//! outside the message's own area (scripts, transforms, transitions) is not read; what of it a browser
//! would show standing still is noted (`declared::undrawn`).
//!
//! A value is read as a browser in standards mode reads it: one that isn't a value of its property
//! leaves the one before it.

mod colors;
mod conditions;
mod declared;
mod media;
mod schemes;
mod selectors;
mod sheet;
mod values;
mod variables;

use std::rc::Rc;

pub(crate) use colors::{Ink, legacy_color};
pub(crate) use declared::{
    Areas, Around, BorderSide, CaseValue, Declared, Display, FamilyValue, FontSize, LayerPaint, LayerSizeValue,
    LineValue, Placement, Stroke, VerticalValue, WeightValue, WhiteSpace,
};
pub(crate) use media::{Media, just_under};
pub(crate) use schemes::ColorSchemes;
pub(crate) use selectors::Ancestor;
pub(crate) use sheet::{
    Budget, Element, MAX_ANCESTORS, MAX_MEDIA_NESTING, MAX_SIBLINGS, Matched, Sheet, View, at_rule_parts, block_end,
    skip_at_rule, without_comments,
};
pub(crate) use values::{Dimension, Scale, attribute_dimension, number};
pub(crate) use variables::Variables;

/// One `property: value` of a declaration block.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Declaration {
    /// In lowercase, but for a custom property's (`--Brand`), whose case counts.
    pub property: Rc<str>,
    /// Trimmed, as written: a picture's address keeps its case.
    pub value: Rc<str>,
    pub important: bool,
}

/// The declarations of a block (`a: b; c: d !important`). A `;` inside brackets or quotes (a
/// `data:` address) is part of its value.
pub(crate) fn declarations(block: &str) -> Vec<Declaration> {
    let bare;
    let block = if block.contains("/*") {
        bare = without_comments(block);
        &bare
    } else {
        block
    };
    split_outside(block, ';').filter_map(declaration).collect()
}

fn declaration(written: &str) -> Option<Declaration> {
    let (property, value) = written.split_once(':')?;
    let property = property.trim();
    let property = if property.starts_with("--") { property.to_owned() } else { property.to_ascii_lowercase() };
    let value = value.trim();
    let (value, important) = match value.rsplit_once('!') {
        Some((before, word)) if word.trim().eq_ignore_ascii_case("important") => (before.trim_end(), true),
        _ => (value, false),
    };
    let is_whole = !property.is_empty() && !value.is_empty();
    is_whole.then(|| Declaration { property: property.into(), value: value.into(), important })
}

/// The characters of `text` outside its strings (`"…"`, `'…'`), with where each is: in one, a bracket
/// or a comma is a character like any other.
pub(crate) fn outside_strings(text: &str) -> impl Iterator<Item = (usize, char)> + '_ {
    let mut string = None;
    text.char_indices().filter(move |&(_, c)| match string {
        Some(quote) => {
            string = string.filter(|_| c != quote);
            false
        }
        None if matches!(c, '"' | '\'') => {
            string = Some(c);
            false
        }
        None => true,
    })
}

/// `text` split at each `separator` that is outside brackets and strings.
pub(crate) fn split_outside(text: &str, separator: char) -> impl Iterator<Item = &str> {
    split_where(text, move |c| c == separator)
}

/// The words of a value, split at whitespace outside brackets and strings: `1px solid rgb(0, 0, 0)`
/// is three.
fn words(value: &str) -> Vec<&str> {
    split_where(value, |c| c.is_ascii_whitespace()).filter(|word| !word.is_empty()).collect()
}

/// `text` split at each character outside brackets and strings that `separates` what is around it.
fn split_where<'t>(text: &'t str, separates: impl Fn(char) -> bool + 't) -> impl Iterator<Item = &'t str> {
    let mut depth = 0usize;
    let separators = outside_strings(text).filter(move |&(_, c)| {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ => {}
        }
        depth == 0 && separates(c)
    });
    split_at(text, separators)
}

/// `text` split at `separators`, characters of it in order, each with where it is.
pub(crate) fn split_at<'t>(
    text: &'t str,
    mut separators: impl Iterator<Item = (usize, char)> + 't,
) -> impl Iterator<Item = &'t str> {
    let mut next = Some(0);
    std::iter::from_fn(move || {
        let start = next?;
        let separator = separators.next();
        next = separator.map(|(at, c)| at + c.len_utf8());
        Some(&text[start..separator.map_or(text.len(), |(at, _)| at)])
    })
}

/// Where the bracket `open` just before `text` closes, as an index into `text`: at the `close` that
/// pairs with it, outside strings.
fn closing(text: &str, open: char, close: char) -> Option<usize> {
    let mut depth = 0usize;
    for (index, c) in outside_strings(text) {
        if c == open {
            depth += 1;
        } else if c == close {
            if depth == 0 {
                return Some(index);
            }
            depth -= 1;
        }
    }
    None
}

/// `text` with the character each of its escapes (`\2022`, `\"`) stands for in its place, as `given`
/// gives it: none for a line's end, which a string goes on past.
fn unescaped(text: &str, given: impl Fn(char) -> char) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text.chars().peekable();
    while let Some(c) = rest.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        let mut digits = String::new();
        while let Some(digit) = rest.next_if(|c| digits.len() < 6 && c.is_ascii_hexdigit()) {
            digits.push(digit);
        }
        let escaped = if digits.is_empty() {
            rest.next().filter(|c| *c != '\n')
        } else {
            rest.next_if(char::is_ascii_whitespace);
            u32::from_str_radix(&digits, 16).ok().and_then(char::from_u32)
        };
        out.extend(escaped.map(&given));
    }
    out
}

/// What a shorthand's one to four `values` give the top, right, bottom and left, or a box's corners
/// from the top left.
fn four<T: Copy>(values: &[T]) -> Option<[T; 4]> {
    match *values {
        [all] => Some([all; 4]),
        [ends, sides] => Some([ends, sides, ends, sides]),
        [top, sides, bottom] => Some([top, sides, bottom, sides]),
        [top, right, bottom, left] => Some([top, right, bottom, left]),
        _ => None,
    }
}

/// The name and arguments of the function `value` is: `rgb` and `0, 0, 0` of `rgb(0, 0, 0)`.
fn function(value: &str) -> Option<(&str, &str)> {
    let (name, arguments) = value.split_once('(')?;
    Some((name.trim(), arguments.strip_suffix(')')?))
}

#[cfg(test)]
mod tests;
