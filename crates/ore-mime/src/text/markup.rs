//! HTML stripped to the text its page shows, in one forward pass over its bytes.
//!
//! Everything looked for is ASCII, which never occurs inside a multi-byte UTF-8 sequence, so
//! cutting at it never splits a character.

use memchr::{memchr, memmem};

use crate::entities;

/// The most ">" marks [`quoted_text`](super::quoted_text) puts on a line: every line costs at most
/// that many, so the text stays linear in the markup however deep it nests.
pub const MAX_QUOTE_LEVELS: usize = 10;

/// Elements dropped together with their content: their text is not part of the message's text.
const DROPPED: [&[u8]; 3] = [b"script", b"style", b"head"];

/// Elements a page sets on lines of their own: their start and end tags end a line of text.
const BLOCKS: [&[u8]; 29] = [
    b"address",
    b"article",
    b"aside",
    b"blockquote",
    b"dd",
    b"div",
    b"dl",
    b"dt",
    b"figcaption",
    b"figure",
    b"footer",
    b"h1",
    b"h2",
    b"h3",
    b"h4",
    b"h5",
    b"h6",
    b"header",
    b"hr",
    b"li",
    b"main",
    b"nav",
    b"ol",
    b"p",
    b"pre",
    b"section",
    b"table",
    b"tr",
    b"ul",
];

/// Elements a page sets side by side: their end tags leave a space, so cells don't run together.
const CELLS: [&[u8]; 2] = [b"td", b"th"];

/// The text of `html`, its quotes marked when `marks_quotes`, its character references decoded and
/// its ends trimmed.
pub(super) fn text(html: &str, marks_quotes: bool) -> String {
    let stripped = strip(html.as_bytes(), marks_quotes);
    let decoded = entities::decode_bytes(&stripped);
    super::as_read(&String::from_utf8_lossy(&decoded)).trim().to_owned()
}

/// The text between the tags of `bytes`.
///
/// A tag runs to its first `>`; a tag with no `>` after it, and everything after it, stays text,
/// and so does a `<` that can't start a tag ("a < b"), as in a browser. A search ahead that fails
/// — for the end of a comment, or of a dropped element — is not repeated: no later one could
/// succeed either.
fn strip(bytes: &[u8], marks_quotes: bool) -> Vec<u8> {
    let mut out = Output::new(bytes.len());
    let mut unclosed = [false; DROPPED.len()];
    let mut comment_end_may_follow = true;
    let mut index = 0;
    while index < bytes.len() {
        let Some(open) = memchr(b'<', &bytes[index..]).map(|offset| index + offset) else {
            out.text(&bytes[index..]);
            break;
        };
        out.text(&bytes[index..open]);
        index = open + 1;
        let Some(&next) = bytes.get(index) else {
            out.text(b"<");
            break;
        };
        if !(next.is_ascii_alphabetic() || matches!(next, b'/' | b'!' | b'?')) {
            out.text(b"<");
            continue;
        }
        if bytes[index..].starts_with(b"!--") {
            let content = index + 3;
            // `<!-->` and `<!--->` are whole, empty comments.
            if let Some(length) =
                [&b">"[..], b"->"].iter().find(|end| bytes[content..].starts_with(end)).map(|end| end.len())
            {
                index = content + length;
                continue;
            }
            if comment_end_may_follow {
                if let Some(end) = memmem::find(&bytes[content..], b"-->") {
                    index = content + end + 3;
                    continue;
                }
                comment_end_may_follow = false;
            }
        }
        let Some(close) = memchr(b'>', &bytes[index..]).map(|offset| index + offset) else {
            // An unfinished tag: it and everything after it stay text.
            out.text(&bytes[open..]);
            break;
        };
        let is_end_tag = next == b'/';
        let name_start = if is_end_tag { index + 1 } else { index };
        index = close + 1;
        // Comments, doctypes and `<?xml …>` name no element.
        if name_start >= close || !bytes[name_start].is_ascii_alphabetic() {
            continue;
        }
        let name_length = bytes[name_start..close].iter().position(|&b| is_html_space(b) || b == b'/');
        let name = &bytes[name_start..name_length.map_or(close, |length| name_start + length)];

        if !is_end_tag
            && let Some(dropped) = DROPPED.iter().position(|dropped| name.eq_ignore_ascii_case(dropped))
            && !unclosed[dropped]
        {
            if let Some(resume) = index_after_end_tag(bytes, DROPPED[dropped], index) {
                out.separate();
                index = resume;
                continue;
            }
            unclosed[dropped] = true;
        }
        if !is_end_tag && name.eq_ignore_ascii_case(b"br") {
            out.break_line();
        } else if is_one_of(name, &BLOCKS) {
            out.end_line();
            if name.eq_ignore_ascii_case(b"pre") {
                out.preformatted = step(out.preformatted, is_end_tag);
            }
            if marks_quotes && name.eq_ignore_ascii_case(b"blockquote") {
                out.quote_level = step(out.quote_level, is_end_tag);
            }
        } else if is_end_tag && is_one_of(name, &CELLS) {
            out.separate();
        }
    }
    out.bytes
}

/// A nesting level after a start tag (one deeper) or an end tag (one shallower, never below none).
fn step(level: usize, is_end_tag: bool) -> usize {
    if is_end_tag { level.saturating_sub(1) } else { level + 1 }
}

fn is_one_of(name: &[u8], names: &[&[u8]]) -> bool {
    names.iter().any(|candidate| name.eq_ignore_ascii_case(candidate))
}

/// Tab, line feed, form feed, carriage return or space.
fn is_html_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | 0x0C | b'\r')
}

/// The index just past the end tag of `name` that first follows `from`: `</name` followed by
/// whitespace, `/` or `>`, through the next `>`.
fn index_after_end_tag(bytes: &[u8], name: &[u8], from: usize) -> Option<usize> {
    let mut candidate = from;
    while let Some(open) = memchr(b'<', &bytes[candidate..]).map(|offset| candidate + offset) {
        candidate = open + 1;
        let name_end = open + 2 + name.len();
        let is_end_tag = bytes.get(open + 1) == Some(&b'/')
            && bytes.get(open + 2..name_end).is_some_and(|written| written.eq_ignore_ascii_case(name))
            && bytes.get(name_end).is_some_and(|&b| is_html_space(b) || b == b'/' || b == b'>');
        if is_end_tag {
            return memchr(b'>', &bytes[name_end..]).map(|offset| name_end + offset + 1);
        }
    }
    None
}

/// The text of a page as it reads, built a piece at a time: whitespace in the source shows as one
/// space between words, and a line break ends the line with no space before or after it.
struct Output {
    bytes: Vec<u8>,
    /// Whitespace met since the last text: one space before the next text on the line.
    space_before: bool,
    /// How deep inside `<pre>`, whose whitespace shows as written.
    preformatted: usize,
    /// How deep inside `<blockquote>`, when quotes are marked.
    quote_level: usize,
}

impl Output {
    fn new(capacity: usize) -> Self {
        Self { bytes: Vec::with_capacity(capacity), space_before: false, preformatted: 0, quote_level: 0 }
    }

    fn at_line_start(&self) -> bool {
        self.bytes.last().is_none_or(|&b| b == b'\n')
    }

    fn text(&mut self, text: &[u8]) {
        if self.preformatted > 0 {
            if self.quote_level == 0 {
                self.bytes.extend_from_slice(text);
                return;
            }
            for &byte in text {
                if self.at_line_start() {
                    self.mark_quote(byte == b'\n' || byte == b'\r');
                }
                self.bytes.push(byte);
            }
            return;
        }
        for &byte in text {
            if is_html_space(byte) {
                self.space_before = true;
                continue;
            }
            // No space starts a line.
            if self.at_line_start() {
                self.mark_quote(false);
            } else if self.space_before {
                self.bytes.push(b' ');
            }
            self.space_before = false;
            self.bytes.push(byte);
        }
    }

    /// At the start of a line in a quote, ">" for each level it is in (at most
    /// [`MAX_QUOTE_LEVELS`]), then a space unless the line is blank: ">> " two levels deep.
    fn mark_quote(&mut self, blank_line: bool) {
        let levels = self.quote_level.min(MAX_QUOTE_LEVELS);
        if levels == 0 {
            return;
        }
        self.bytes.extend(std::iter::repeat_n(b'>', levels));
        if !blank_line {
            self.bytes.push(b' ');
        }
    }

    /// Keeps the words on either side apart: a cell ended, or an element was dropped between them.
    fn separate(&mut self) {
        self.space_before = true;
    }

    /// `<br>`: every one starts a new line.
    fn break_line(&mut self) {
        self.space_before = false;
        if self.at_line_start() {
            self.mark_quote(true);
        }
        self.bytes.push(b'\n');
    }

    /// The edge of a block: the text before it ends its line, once.
    fn end_line(&mut self) {
        self.space_before = false;
        if self.bytes.last().is_some_and(|&b| b != b'\n') {
            self.bytes.push(b'\n');
        }
    }
}
