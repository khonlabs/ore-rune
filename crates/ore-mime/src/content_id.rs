//! Content-IDs as a message names its parts (`<logo@example.com>`) and as its HTML refers to them
//! (`cid:logo@example.com`, RFC 2392).

use std::collections::HashSet;

use crate::headers::percent_decoded;

/// `id` without its angle brackets or surrounding whitespace.
pub fn bare(id: &str) -> &str {
    id.trim_matches(|c: char| c == '<' || c == '>' || c.is_whitespace())
}

/// `id` as ids are compared: bare and in lowercase.
pub fn normalized(id: &str) -> String {
    bare(id).to_lowercase()
}

/// The Content-IDs `html` refers to with `cid:` URLs, normalized. One pass: a URL runs to the
/// first quote, bracket, parenthesis or whitespace, and its escapes are decoded.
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
        let length = bytes[index..]
            .iter()
            .position(|b| matches!(b, b'"' | b'\'' | b'<' | b'>' | b'(' | b')' | b' ' | b'\t' | b'\r' | b'\n'))
            .unwrap_or(bytes.len() - index);
        let url = String::from_utf8_lossy(&percent_decoded(&html[index..index + length])).into_owned();
        let id = normalized(&url);
        if !id.is_empty() {
            ids.insert(id);
        }
        index += length;
    }
    ids
}

#[cfg(test)]
mod tests;
