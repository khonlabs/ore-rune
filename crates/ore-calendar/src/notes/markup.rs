//! Notes in HTML cut into what they say and the tags around it, the way a browser cuts them, but
//! for one thing: a `<` that starts no tag ("x < 5", "Bob <bob@example.com>", "<https://…>") is
//! words, not a broken tag.

use std::borrow::Cow;

/// A run of notes: words, or a tag around them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Piece<'a> {
    /// Words as written, character references and all.
    Words(&'a str),
    Tag(Tag<'a>),
    /// A comment or a declaration (`<!DOCTYPE html>`, `<?xml …?>`), which says nothing to read.
    Aside,
}

/// An element's opening or closing tag.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Tag<'a> {
    /// In lowercase.
    pub(super) name: String,
    pub(super) closing: bool,
    /// What the tag holds after its name, up to its `>`.
    attributes: &'a str,
}

impl Tag<'_> {
    /// The value of attribute `name`, its character references read.
    pub(super) fn attribute(&self, name: &str) -> Option<Cow<'_, str>> {
        let mut attributes = Attributes { rest: self.attributes };
        attributes.find(|(found, _)| found.eq_ignore_ascii_case(name)).map(|(_, value)| decode(value))
    }
}

/// Elements whose words are not text to read: a stylesheet, a script, a page's title.
const UNREAD: &[&str] = &["script", "style", "title"];

/// Whether `notes` hold any markup at all: notes that hold none are plain text.
pub(super) fn has_markup(notes: &str) -> bool {
    Pieces::new(notes).any(|piece| !matches!(piece, Piece::Words(_)))
}

/// The pieces of notes in order. Linear however the notes are crafted: each part of them is
/// looked at a set number of times.
pub(super) struct Pieces<'a> {
    notes: &'a str,
    /// Where the next piece starts.
    at: usize,
    /// The tag after words just read, kept for the call after, with where it ends.
    next: Option<(Piece<'a>, usize)>,
    /// An element whose words are skipped, just opened.
    unread: Option<&'static str>,
}

impl<'a> Pieces<'a> {
    pub(super) fn new(notes: &'a str) -> Self {
        Self { notes, at: 0, next: None, unread: None }
    }
}

impl<'a> Iterator for Pieces<'a> {
    type Item = Piece<'a>;

    fn next(&mut self) -> Option<Piece<'a>> {
        if let Some((piece, end)) = self.next.take() {
            self.at = end;
            return Some(piece);
        }
        if let Some(name) = self.unread.take() {
            self.at = closing_tag(self.notes, self.at, name).unwrap_or(self.notes.len());
        }
        let start = self.at;
        let mut from = start;
        while let Some(open) = self.notes[from..].find('<').map(|found| from + found) {
            let Some((piece, end)) = markup(self.notes, open) else {
                from = open + 1;
                continue;
            };
            if let Piece::Tag(Tag { name, closing: false, .. }) = &piece {
                self.unread = UNREAD.iter().copied().find(|unread| unread == name);
            }
            if open == start {
                self.at = end;
                return Some(piece);
            }
            self.next = Some((piece, end));
            self.at = open;
            return Some(Piece::Words(&self.notes[start..open]));
        }
        self.at = self.notes.len();
        (start < self.notes.len()).then(|| Piece::Words(&self.notes[start..]))
    }
}

/// The markup starting at the `<` at `open`, and where it ends; `None` when that `<` starts none.
/// A tag the notes end inside reaches their end, as a browser drops it.
fn markup(notes: &str, open: usize) -> Option<(Piece<'_>, usize)> {
    let after = &notes[open + 1..];
    if let Some(comment) = after.strip_prefix("!--") {
        let end = comment.find("-->").map_or(notes.len(), |end| open + "<!--".len() + end + "-->".len());
        return Some((Piece::Aside, end));
    }
    if after.starts_with(['!', '?']) {
        let end = after.find('>').map_or(notes.len(), |end| open + 1 + end + 1);
        return Some((Piece::Aside, end));
    }
    let (closing, body) = after.strip_prefix('/').map_or((false, after), |body| (true, body));
    if !body.starts_with(|c: char| c.is_ascii_alphabetic()) {
        return None;
    }
    let name_length = body.find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':')));
    let name_length = name_length.unwrap_or(body.len());
    let rest = &body[name_length..];
    // An element's name ends at a space or its tag's end; an address's first word ends elsewhere.
    if !(rest.starts_with(|c: char| c.is_ascii_whitespace() || c == '>') || rest.starts_with("/>")) {
        return None;
    }
    let mut attributes = Attributes { rest };
    attributes.by_ref().for_each(drop);
    let held = rest.len() - attributes.rest.len();
    let start = notes.len() - rest.len();
    let end = if attributes.rest.is_empty() { notes.len() } else { start + held + 1 };
    let tag = Tag { name: body[..name_length].to_ascii_lowercase(), closing, attributes: &rest[..held] };
    Some((Piece::Tag(tag), end))
}

/// Where the tag closing element `name` starts in `notes` at or after `from`.
fn closing_tag(notes: &str, from: usize, name: &str) -> Option<usize> {
    notes[from..].match_indices("</").map(|(at, _)| from + at).find(|&at| {
        let after = &notes[at + 2..];
        after.get(..name.len()).is_some_and(|found| found.eq_ignore_ascii_case(name))
            && !after[name.len()..].starts_with(|c: char| c.is_ascii_alphanumeric())
    })
}

/// A tag's attributes as names and values, read up to its `>`, which is left in `rest`: a `>`
/// inside a quoted value is part of the value. Left empty when the notes end first.
struct Attributes<'a> {
    rest: &'a str,
}

impl<'a> Iterator for Attributes<'a> {
    type Item = (&'a str, &'a str);

    fn next(&mut self) -> Option<(&'a str, &'a str)> {
        let rest = self.rest.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == '/');
        let Some(first) = rest.chars().next().filter(|&c| c != '>') else {
            self.rest = rest;
            return None;
        };
        // A name's first character can be anything but the tag's end, a stray `=` included.
        let after_first = &rest[first.len_utf8()..];
        let name_length = after_first.find(|c: char| c.is_ascii_whitespace() || matches!(c, '/' | '>' | '='));
        let name_length = first.len_utf8() + name_length.unwrap_or(after_first.len());
        let (name, after_name) = rest.split_at(name_length);
        let Some(value) = after_name.trim_start_matches(|c: char| c.is_ascii_whitespace()).strip_prefix('=') else {
            self.rest = after_name;
            return Some((name, ""));
        };
        let value = value.trim_start_matches(|c: char| c.is_ascii_whitespace());
        let (value, after) = match value.chars().next() {
            Some(quote @ ('"' | '\'')) => {
                let quoted = &value[1..];
                match quoted.find(quote) {
                    Some(end) => (&quoted[..end], &quoted[end + 1..]),
                    None => (quoted, ""),
                }
            }
            _ => {
                let end = value.find(|c: char| c.is_ascii_whitespace() || c == '>').unwrap_or(value.len());
                value.split_at(end)
            }
        };
        self.rest = after;
        Some((name, value))
    }
}

/// `words` with their character references read as the characters they stand for. An `&` that
/// starts none stays.
pub(super) fn decode(words: &str) -> Cow<'_, str> {
    if !words.contains('&') {
        return Cow::Borrowed(words);
    }
    let mut decoded = String::with_capacity(words.len());
    let mut rest = words;
    while let Some(at) = rest.find('&') {
        decoded.push_str(&rest[..at]);
        rest = &rest[at..];
        // The longest reference read here, `&#x10FFFF;`, is ten bytes.
        let end = rest.bytes().take(10).position(|b| b == b';');
        match end.and_then(|end| Some((named(&rest[1..end]).or_else(|| numbered(&rest[1..end]))?, end))) {
            Some((c, end)) => {
                decoded.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                decoded.push('&');
                rest = &rest[1..];
            }
        }
    }
    decoded.push_str(rest);
    Cow::Owned(decoded)
}

/// The character a named reference stands for: those calendars write, and the punctuation and signs
/// other programs' editors do.
fn named(name: &str) -> Option<char> {
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => '\u{a0}',
        "ndash" => '–',
        "mdash" => '—',
        "lsquo" => '‘',
        "rsquo" => '’',
        "ldquo" => '“',
        "rdquo" => '”',
        "laquo" => '«',
        "raquo" => '»',
        "hellip" => '…',
        "bull" => '•',
        "middot" => '·',
        "copy" => '©',
        "reg" => '®',
        "trade" => '™',
        "deg" => '°',
        "times" => '×',
        "euro" => '€',
        "pound" => '£',
        "rarr" => '→',
        _ => return None,
    })
}

/// The character a numbered reference's `code` (`#233`, `#xE9`) stands for. A control character
/// stands for nothing a person reads.
fn numbered(code: &str) -> Option<char> {
    let number = match code.strip_prefix("#x").or_else(|| code.strip_prefix("#X")) {
        Some(hex) => u32::from_str_radix(hex, 16).ok()?,
        None => code.strip_prefix('#')?.parse().ok()?,
    };
    char::from_u32(number).filter(|c| !c.is_control())
}

#[cfg(test)]
mod tests;
