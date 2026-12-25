//! A message's text as it reads: for search, previews and the text a reply quotes, not for display.

mod markup;

use std::borrow::Cow;

use unicode_segmentation::UnicodeSegmentation as _;

use crate::entities;
pub use markup::MAX_QUOTE_LEVELS;

/// `text` with its character references decoded, as search and previews read it: see [`as_read`].
pub fn decode_entities(text: &str) -> Cow<'_, str> {
    match entities::decode(text) {
        Cow::Borrowed(text) => as_read(text),
        Cow::Owned(decoded) => Cow::Owned(as_read(&decoded).into_owned()),
    }
}

/// Text from a page as search and previews read it: a no-break space is a space, and the soft
/// hyphen and the zero-width non-joiner, which only shape how a word breaks or joins, are nothing.
pub(crate) fn as_read(text: &str) -> Cow<'_, str> {
    if !text.contains(['\u{A0}', '\u{AD}', '\u{200C}']) {
        return Cow::Borrowed(text);
    }
    Cow::Owned(
        text.chars()
            .filter(|c| !matches!(c, '\u{AD}' | '\u{200C}'))
            .map(|c| if c == '\u{A0}' { ' ' } else { c })
            .collect(),
    )
}

/// Length of a preview, in characters.
pub const PREVIEW_LEN: usize = 200;
/// Longest line read as the "On … wrote:" that starts a quoted reply.
const MAX_ATTRIBUTION_LEN: usize = 1_000;

/// HTML as its page reads, in plain text.
///
/// One forward pass over the bytes, linear however hostile the markup. A tag runs to its first `>`;
/// a tag with no `>` after it, and everything after it, is text. Comments are dropped whole, and
/// `<script>`, `<style>` and `<head>` with their content. `<br>` and the edges of blocks are line
/// breaks, the end of a table cell a space, and whitespace one space, as a page shows it (inside
/// `<pre>`, as written). Character references are decoded.
pub fn plain_text(html: &str) -> String {
    markup::text(html, false)
}

/// [`plain_text`] with the text in a `<blockquote>` behind a ">" for each level it is nested in,
/// then a space (">> " two levels deep), as a text part shows it and as a reply nests its quotes:
/// Gmail, Apple Mail and Thunderbird put the conversation a reply quotes in blockquotes. A blank
/// line in a quote keeps its marks, so the quote doesn't break there. Levels past
/// [`MAX_QUOTE_LEVELS`] add no more marks.
pub fn quoted_text(html: &str) -> String {
    markup::text(html, true)
}

/// The text to search a message by: its text part, or its HTML part as text when the text part is
/// missing or blank.
pub fn searchable_text<'t>(plain: Option<&'t str>, html: Option<&str>) -> Cow<'t, str> {
    readable(plain, html, plain_text)
}

/// The text a reply quotes and a forward carries: the text part, or the HTML part when the text
/// part is missing or blank, its quotes marked ([`quoted_text`]).
pub fn quotable_text<'t>(plain: Option<&'t str>, html: Option<&str>) -> Cow<'t, str> {
    readable(plain, html, quoted_text)
}

fn readable<'t>(plain: Option<&'t str>, html: Option<&str>, convert: fn(&str) -> String) -> Cow<'t, str> {
    match (plain, html) {
        (Some(plain), _) if !plain.trim().is_empty() => Cow::Borrowed(plain),
        (_, Some(html)) => Cow::Owned(convert(html)),
        _ => Cow::Borrowed(""),
    }
}

/// A one-line preview of `text`, at most `max_len` characters: quoted lines (`> …`) and the quoted
/// reply an "On … wrote:" line starts are skipped, and whitespace runs are one space. What says
/// nothing in a line of a list is left out: the characters no one sees that newsletters pad their
/// first line with, lines drawn in plain text, and what mail programs write in a text part where the
/// page shows a picture or a link ([`stand_in`]).
///
/// Reads the text once, a character at a time, and stops as soon as the preview is full: a huge
/// line is read only as far as the preview goes. Keeps at most four scalars per character on
/// average, as one character can hold any number of combining marks and the preview is stored and
/// drawn in every list row.
pub fn snippet(text: &str, max_len: usize) -> String {
    let mut preview = Preview { text: String::new(), characters: 0, scalars: 0, max_len };
    let mut line = Line::Start;
    // Where what is left out ends.
    let mut from = 0;
    for (index, character) in text.grapheme_indices(true) {
        if index < from {
            continue;
        }
        let first = character.chars().next().unwrap_or(' ');
        if is_line_break(first) {
            line = Line::Start;
            continue;
        }
        if character.chars().all(is_invisible)
            || is_direction_mark(first) && !matches!(line, Line::Words { space_before: false })
        {
            continue;
        }
        let left_out = match line {
            Line::Quoted => None,
            Line::Start => drawn_line(&text[index..]).or_else(|| stand_in(&text[index..])),
            Line::Words { .. } => stand_in(&text[index..]).or_else(|| link_target(&text[index..])),
        };
        if let Some(length) = left_out {
            from = index + length;
            continue;
        }
        let spaced = match line {
            Line::Quoted => continue,
            Line::Start if first.is_whitespace() => continue,
            Line::Words { .. } if first.is_whitespace() => {
                line = Line::Words { space_before: true };
                continue;
            }
            Line::Start if first == '>' => {
                line = Line::Quoted;
                continue;
            }
            Line::Start if starts_quoted_reply(&text[index..]) => break,
            // A new line is a new word: a space apart from the last line's.
            Line::Start => true,
            Line::Words { space_before } => space_before,
        };
        if !preview.push(character, spaced) {
            break;
        }
        line = Line::Words { space_before: false };
    }
    preview.text
}

/// Where [`snippet`] is in the line it reads.
#[derive(Clone, Copy)]
enum Line {
    /// Before the line's first character, which says what the line is.
    Start,
    /// In a line of text; `space_before` once whitespace follows the last character.
    Words { space_before: bool },
    /// In a quoted line, skipped to its end.
    Quoted,
}

/// A preview being filled: never past `max_len` characters or four scalars a character.
struct Preview {
    text: String,
    characters: usize,
    scalars: usize,
    max_len: usize,
}

impl Preview {
    /// Adds `character`, after a space when `spaced` and the preview has text. False, adding
    /// nothing, when it doesn't fit: the preview is full.
    fn push(&mut self, character: &str, spaced: bool) -> bool {
        let space = usize::from(spaced && !self.text.is_empty());
        let scalars = character.chars().count() + space;
        if self.characters + space + 1 > self.max_len || self.scalars + scalars > 4 * self.max_len {
            return false;
        }
        if space > 0 {
            self.text.push(' ');
        }
        self.text.push_str(character);
        self.characters += space + 1;
        self.scalars += scalars;
        true
    }
}

/// Longest address or name read as part of what a mail program writes for a picture or a link.
const MAX_STAND_IN: usize = 2_000;

/// The length of what `rest` starts with, when a mail program wrote it where the page shows a
/// picture: `[cid:image001.png@01DB4A2E]` as Outlook does, `[image: Logo]` as Gmail does.
fn stand_in(rest: &str) -> Option<usize> {
    ["[cid:", "[image: "].iter().any(|start| rest.starts_with(start)).then(|| closed(rest, ']')).flatten()
}

/// The length of the address `rest` starts with, when a mail program wrote it after the words of a
/// link: `<https://ore.example/a?b=c>`, which can be longer than the preview.
fn link_target(rest: &str) -> Option<usize> {
    ["<http://", "<https://", "<mailto:"]
        .iter()
        .any(|start| rest.starts_with(start))
        .then(|| closed(rest, '>'))
        .flatten()
}

/// The length of `rest` up to and with the first `end`, when that is on its line and near.
fn closed(rest: &str, end: char) -> Option<usize> {
    let (index, _) =
        rest.char_indices().take(MAX_STAND_IN).take_while(|&(_, c)| !is_line_break(c)).find(|&(_, c)| c == end)?;
    Some(index + end.len_utf8())
}

/// The length of the line `rest` starts with, when it is drawn across the page: one mark, over
/// and over.
fn drawn_line(rest: &str) -> Option<usize> {
    const FEWEST: usize = 5;
    let mark = rest.chars().next().filter(|c| matches!(c, '-' | '_' | '=' | '*' | '~' | '#'))?;
    let marks = rest.len() - rest.trim_start_matches(mark).len();
    let ends = rest[marks..].chars().find(|c| !matches!(c, ' ' | '\t')).is_none_or(is_line_break);
    (marks >= FEWEST && ends).then_some(marks)
}

/// Characters that take no room, which newsletters repeat to pad a preview line: zero-width
/// spaces and joiners, the combining grapheme joiner, the soft hyphen, the word joiner and the
/// byte order mark.
pub(crate) fn is_invisible(c: char) -> bool {
    matches!(c, '\u{AD}' | '\u{34F}' | '\u{200B}'..='\u{200D}' | '\u{2060}' | '\u{FEFF}')
}

/// A character that only says which way what is next to it reads.
fn is_direction_mark(c: char) -> bool {
    matches!(c, '\u{200E}' | '\u{200F}')
}

/// Every character that ends a line: LF, CR, the vertical tab and form feed, NEL, and the Unicode
/// line and paragraph separators.
fn is_line_break(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// Whether `rest` starts with a line like "On Mon, 16 Nov 2026, Pat wrote:", which starts a quoted
/// reply. Such a line is short: a longer one is just text, and is not read to its end here.
fn starts_quoted_reply(rest: &str) -> bool {
    if !rest.starts_with("On ") {
        return false;
    }
    let mut end = rest.len();
    for (count, (index, c)) in rest.char_indices().enumerate() {
        if is_line_break(c) {
            end = index;
            break;
        }
        if count == MAX_ATTRIBUTION_LEN {
            return false;
        }
    }
    rest[..end].trim_end().ends_with("wrote:")
}

#[cfg(test)]
mod tests;
