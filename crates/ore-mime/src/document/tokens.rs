//! HTML read into tags and text, in one forward pass over its bytes, as a browser's tokenizer reads
//! it where that matters for showing a message: comments, doctypes and processing instructions are
//! skipped, attribute values may be quoted either way or not at all, the elements whose content is
//! not markup (`script`, `title`, `textarea`…) are skipped whole, and a style sheet's text is one
//! token of its own.
//!
//! Every search ahead runs from where the last one stopped, and one that fails ends the input (an
//! unclosed comment or attribute value runs to the end, as in a browser), so the work is linear in
//! the length of the HTML however it is crafted. Everything looked for is ASCII, which never occurs
//! inside a multi-byte UTF-8 sequence, so cutting at it never splits a character.

use std::borrow::Cow;

use memchr::{memchr, memmem};

use crate::entities;

/// Elements whose content is text a page never shows here, skipped together with their tags.
const SKIPPED: [&str; 8] = ["script", "title", "textarea", "xmp", "iframe", "noembed", "noframes", "noscript"];

/// One piece of HTML.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Token<'a> {
    Start(Tag<'a>),
    /// An end tag, by its lowercase name.
    End(Cow<'a, str>),
    /// Text as written, its character references not yet decoded.
    Text(&'a str),
    /// The text of a `<style>` element: a style sheet.
    Style(&'a str),
}

/// A start tag.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Tag<'a> {
    /// In lowercase.
    pub name: Cow<'a, str>,
    /// Names in lowercase, values with their character references decoded; the first of a
    /// repeated name wins.
    pub attributes: Vec<(Cow<'a, str>, Cow<'a, str>)>,
}

impl Tag<'_> {
    pub fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_ref())
    }
}

/// The tokens of an HTML document, in order.
pub(crate) struct Tokens<'a> {
    html: &'a str,
    index: usize,
}

impl<'a> Tokens<'a> {
    pub fn new(html: &'a str) -> Self {
        Self { html, index: 0 }
    }

    fn bytes(&self) -> &'a [u8] {
        self.html.as_bytes()
    }

    /// Moves to the end: what is left belongs to something that never closes.
    fn finish(&mut self) -> Option<Token<'a>> {
        self.index = self.html.len();
        None
    }

    /// Past the next `>` at or after `from`, or to the end.
    fn skip_past_gt(&mut self, from: usize) {
        self.index = memchr(b'>', &self.bytes()[from..]).map_or(self.html.len(), |offset| from + offset + 1);
    }

    /// After `<!`: a comment, through its `-->`, or a doctype, CDATA or other declaration, through
    /// its `>`. An unclosed comment runs to the end.
    fn declaration(&mut self, after_bang: usize) {
        let bytes = self.bytes();
        if !bytes[after_bang..].starts_with(b"--") {
            return self.skip_past_gt(after_bang);
        }
        let content = after_bang + 2;
        // `<!-->` and `<!--->` are whole, empty comments.
        for empty_end in [&b">"[..], b"->"] {
            if bytes[content..].starts_with(empty_end) {
                self.index = content + empty_end.len();
                return;
            }
        }
        self.index = memmem::find(&bytes[content..], b"-->").map_or(self.html.len(), |end| content + end + 3);
    }

    /// The tag starting after `<` at `start`, whose first byte is a letter. `None` when it never
    /// closes: a browser drops a tag cut off by the end.
    fn start_tag(&mut self, start: usize) -> Option<Tag<'a>> {
        let bytes = self.bytes();
        let name_end = start + bytes[start..].iter().position(|&b| is_space(b) || b == b'/' || b == b'>')?;
        let name = lowercase(&self.html[start..name_end]);
        let mut attributes: Vec<(Cow<'a, str>, Cow<'a, str>)> = Vec::new();
        let mut index = name_end;
        loop {
            index += bytes[index..].iter().position(|&b| !is_space(b) && b != b'/')?;
            if bytes[index] == b'>' {
                self.index = index + 1;
                return Some(Tag { name, attributes });
            }
            let key_start = index;
            index += bytes[index + 1..].iter().position(|&b| is_space(b) || matches!(b, b'/' | b'>' | b'='))? + 1;
            let key = lowercase(&self.html[key_start..index]);
            index += bytes[index..].iter().position(|&b| !is_space(b))?;
            let mut value = Cow::Borrowed("");
            if bytes[index] == b'=' {
                index += 1;
                index += bytes[index..].iter().position(|&b| !is_space(b))?;
                let (value_start, value_end, next) = match bytes[index] {
                    quote @ (b'"' | b'\'') => {
                        let end = index + 1 + memchr(quote, &bytes[index + 1..])?;
                        (index + 1, end, end + 1)
                    }
                    b'>' => (index, index, index),
                    _ => {
                        let end = index + bytes[index..].iter().position(|&b| is_space(b) || b == b'>')?;
                        (index, end, end)
                    }
                };
                value = entities::decode(&self.html[value_start..value_end]);
                index = next;
            }
            if !attributes.iter().any(|(existing, _)| *existing == key) {
                attributes.push((key, value));
            }
        }
    }

    /// The text up to the end tag of `name` that first follows (`</name` and then whitespace, `/`
    /// or `>`), moving past that tag; or the rest, when it never comes.
    fn raw_text(&mut self, name: &str) -> &'a str {
        let html = self.html;
        let bytes = html.as_bytes();
        let start = self.index;
        let mut from = start;
        while let Some(offset) = memchr(b'<', &bytes[from..]) {
            let open = from + offset;
            from = open + 1;
            let name_end = open + 2 + name.len();
            let closes = bytes.get(open + 1) == Some(&b'/')
                && bytes.get(open + 2..name_end).is_some_and(|written| written.eq_ignore_ascii_case(name.as_bytes()))
                && bytes.get(name_end).is_some_and(|&b| is_space(b) || b == b'/' || b == b'>');
            if closes {
                self.skip_past_gt(name_end);
                return &html[start..open];
            }
        }
        self.index = html.len();
        &html[start..]
    }
}

impl<'a> Iterator for Tokens<'a> {
    type Item = Token<'a>;

    fn next(&mut self) -> Option<Token<'a>> {
        loop {
            let bytes = self.bytes();
            let start = self.index;
            if start >= bytes.len() {
                return None;
            }
            if bytes[start] != b'<' {
                let end = memchr(b'<', &bytes[start..]).map_or(bytes.len(), |offset| start + offset);
                self.index = end;
                return Some(Token::Text(&self.html[start..end]));
            }
            let after = start + 1;
            match bytes.get(after) {
                Some(b'!') => self.declaration(after + 1),
                Some(b'?') => self.skip_past_gt(after),
                Some(b'/') => match bytes.get(after + 1) {
                    Some(b) if b.is_ascii_alphabetic() => {
                        let name_start = after + 1;
                        let Some(name_length) =
                            bytes[name_start..].iter().position(|&b| is_space(b) || b == b'/' || b == b'>')
                        else {
                            return self.finish();
                        };
                        let name = lowercase(&self.html[name_start..name_start + name_length]);
                        self.skip_past_gt(name_start + name_length);
                        return Some(Token::End(name));
                    }
                    // `</>` is nothing; `</` and anything else but a letter is a bogus comment.
                    Some(b'>') => self.index = after + 2,
                    Some(_) => self.skip_past_gt(after + 1),
                    None => {
                        self.index = bytes.len();
                        return Some(Token::Text(&self.html[start..]));
                    }
                },
                Some(b) if b.is_ascii_alphabetic() => {
                    let Some(tag) = self.start_tag(after) else { return self.finish() };
                    if SKIPPED.contains(&tag.name.as_ref()) {
                        self.raw_text(&tag.name);
                        continue;
                    }
                    if tag.name == "style" {
                        return Some(Token::Style(self.raw_text("style")));
                    }
                    if tag.name == "plaintext" {
                        let rest = &self.html[self.index..];
                        self.index = bytes.len();
                        return Some(Token::Text(rest));
                    }
                    return Some(Token::Start(tag));
                }
                // A `<` that starts no markup is text: "a < b".
                _ => {
                    let end = memchr(b'<', &bytes[after..]).map_or(bytes.len(), |offset| after + offset);
                    self.index = end;
                    return Some(Token::Text(&self.html[start..end]));
                }
            }
        }
    }
}

/// Tab, line feed, form feed, carriage return or space.
pub(crate) fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | 0x0C | b'\r')
}

/// `name` in ASCII lowercase, borrowed when it already is.
fn lowercase(name: &str) -> Cow<'_, str> {
    if name.bytes().any(|b| b.is_ascii_uppercase()) {
        Cow::Owned(name.to_ascii_lowercase())
    } else {
        Cow::Borrowed(name)
    }
}

#[cfg(test)]
mod tests;
