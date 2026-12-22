//! Content-IDs as a message names its parts (`<logo@example.com>`) and as its HTML refers to them
//! (`cid:logo@example.com`, RFC 2392).

use std::borrow::Cow;
use std::collections::HashSet;

use crate::entities;
use crate::headers::percent_decoded;

/// `id` without its angle brackets or surrounding whitespace.
pub fn bare(id: &str) -> &str {
    id.trim_matches(|c: char| c == '<' || c == '>' || c.is_whitespace())
}

/// `id` as ids are compared: bare and in lowercase.
pub fn normalized(id: &str) -> String {
    bare(id).to_lowercase()
}

/// The Content-ID the `cid:` address `url` names, normalized; `None` for any other address, or one
/// that names none.
pub fn named_by(url: &str) -> Option<String> {
    let (scheme, id) = url.trim().split_once(':')?;
    let id = normalized(&String::from_utf8_lossy(&percent_decoded(id)));
    (scheme.eq_ignore_ascii_case("cid") && !id.is_empty()).then_some(id)
}

/// `id`, normalized, as Ore sends a picture under it: one that can't be written in a header and a
/// `cid:` address alike ([`is_plain`]) has what can't be written as `=` and its two hex digits.
pub fn plain(id: &str) -> Cow<'_, str> {
    if is_plain(id) {
        return Cow::Borrowed(id);
    }
    let mut plain = String::with_capacity(id.len() + 16);
    for byte in id.bytes() {
        if is_plain_byte(byte) {
            plain.push(char::from(byte));
        } else {
            plain.push_str(&format!("={byte:02x}"));
        }
    }
    Cow::Owned(plain)
}

/// Whether a Content-ID can be written in a `cid:` address and a header as it is: printable ASCII,
/// no space, quote, bracket, parenthesis or percent sign.
pub fn is_plain(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(is_plain_byte)
}

fn is_plain_byte(byte: u8) -> bool {
    byte.is_ascii_graphic() && !b"\"'<>()%\\".contains(&byte)
}

/// The Content-IDs `html` refers to with `cid:` URLs, normalized. One pass: a URL runs to the
/// first quote, bracket, parenthesis or whitespace, written as it is or as a character reference
/// (`url(&quot;cid:…&quot;)` in a `style`), and its escapes are decoded.
pub fn referenced(html: &str) -> HashSet<String> {
    let bytes = html.as_bytes();
    let mut ids = HashSet::new();
    let mut index = 0;
    while let Some(offset) = memchr::memchr(b':', &bytes[index..]) {
        let colon = index + offset;
        index = colon + 1;
        let is_cid = colon >= 3 && bytes[colon - 3..colon].eq_ignore_ascii_case(b"cid");
        if !is_cid {
            continue;
        }
        let written = up_to_end(&html[index..]);
        let id = normalized(&String::from_utf8_lossy(&percent_decoded(up_to_end(&entities::decode(written)))));
        if !id.is_empty() {
            ids.insert(id);
        }
        index += written.len();
    }
    ids
}

/// `text` up to the first character a URL in HTML or CSS ends at.
fn up_to_end(text: &str) -> &str {
    let end = text.find(['"', '\'', '<', '>', '(', ')', ' ', '\t', '\r', '\n']);
    &text[..end.unwrap_or(text.len())]
}

#[cfg(test)]
mod tests;
