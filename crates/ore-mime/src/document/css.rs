//! What an element's styles declare: from its `style` attribute and the page's style sheets, in
//! the order CSS applies them. What is kept is what lays a message's page out and shows it: what
//! hides, how boxes take room and where they stand, what is painted on them, how text is set, and
//! the colour schemes and widths the page tells apart. What would run, load fonts, animate or reach
//! outside the message's own area (scripts, transforms, transitions) is not read.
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

pub(crate) use colors::{Ink, legacy_color};
pub(crate) use declared::{
    Areas, Around, BorderSide, CaseValue, Declared, Display, FamilyValue, FontSize, LayerPaint, LayerSizeValue,
    LineValue, Placement, Stroke, VerticalValue, WeightValue, WhiteSpace,
};
pub(crate) use media::Media;
pub(crate) use schemes::ColorSchemes;
pub(crate) use selectors::Ancestor;
pub(crate) use sheet::{
    Budget, Element, MAX_ANCESTORS, MAX_MEDIA_NESTING, MAX_SIBLINGS, Matched, Sheet, View, block_end, skip_at_rule,
    without_comments,
};
pub(crate) use values::{Dimension, Scale, attribute_dimension, number};
pub(crate) use variables::Variables;

/// One `property: value` of a declaration block.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Declaration {
    /// In lowercase, but for a custom property's (`--Brand`), whose case counts.
    pub property: String,
    /// Trimmed, as written: a picture's address keeps its case.
    pub value: String,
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
    (!property.is_empty() && !value.is_empty()).then(|| Declaration { property, value: value.to_owned(), important })
}

/// `text` split at each `separator` that is outside brackets and quotes.
pub(crate) fn split_outside(text: &str, separator: char) -> impl Iterator<Item = &str> {
    let mut depth = 0usize;
    let mut quote = None;
    let mut start = 0;
    let mut pieces = Vec::new();
    for (index, c) in text.char_indices() {
        match (quote, c) {
            (Some(open), c) if c == open => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '(') => depth += 1,
            (None, ')') => depth = depth.saturating_sub(1),
            (None, c) if c == separator && depth == 0 => {
                pieces.push(&text[start..index]);
                start = index + c.len_utf8();
            }
            _ => {}
        }
    }
    pieces.push(&text[start..]);
    pieces.into_iter()
}

/// The words of a value, split at whitespace outside brackets and quotes: `1px solid rgb(0, 0, 0)`
/// is three.
fn words(value: &str) -> Vec<&str> {
    let mut words = Vec::new();
    let (mut depth, mut quote, mut start) = (0usize, None, None);
    for (index, c) in value.char_indices() {
        if quote.is_none() && depth == 0 && c.is_ascii_whitespace() {
            words.extend(start.take().map(|start| &value[start..index]));
            continue;
        }
        start.get_or_insert(index);
        match (quote, c) {
            (Some(open), c) if c == open => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '(') => depth += 1,
            (None, ')') => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    words.extend(start.map(|start| &value[start..]));
    words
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
