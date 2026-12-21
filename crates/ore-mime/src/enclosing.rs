//! An answer's HTML, as Gmail writes one: the person's text, then the message it encloses as it was
//! written, under the block that introduces it ([`ore_core::Enclosure`]). A forward sets the
//! original out below its forwarded block; a reply quotes it beside a line, under its attribution.

use ore_core::{Enclosed, Enclosure};

use crate::content_id;
use crate::linkify::{escape_into, line_to_html};

/// How a reply's quote is set apart, as Gmail sets it: a grey line down its left.
pub(crate) const QUOTE_STYLE: &str = "margin:0px 0px 0px 0.8ex;border-left:1px solid rgb(204,204,204);padding-left:1ex";

/// The HTML of a message saying `own`, the person's text as HTML ([`lines`] of what they typed, or
/// what they formatted), above `enclosure`. An original of plain text alone goes as its [`lines`].
pub fn html(own: &str, enclosure: &Enclosure) -> String {
    let original = match &enclosure.html {
        Some(html) => html.clone(),
        None => lines(&enclosure.said),
    };
    let mut html = String::with_capacity(own.len() * 2 + enclosure.head.len() * 2 + original.len() + 512);
    html.push_str("<div dir=\"auto\">");
    html.push_str(own);
    html.push_str("</div><br><div class=\"gmail_quote\"><div dir=\"ltr\" class=\"gmail_attr\">");
    for (index, line) in enclosure.head.lines().enumerate() {
        if index > 0 {
            html.push_str("<br>");
        }
        escape_into(line, &mut html);
    }
    html.push_str("<br></div>");
    match enclosure.kind {
        Enclosed::Forward => {
            html.push_str("<br><br>");
            html.push_str(&original);
        }
        Enclosed::Quote => {
            html.push_str("<blockquote class=\"gmail_quote\" style=\"");
            html.push_str(QUOTE_STYLE);
            html.push_str("\">");
            html.push_str(&original);
            html.push_str("</blockquote>");
        }
    }
    html.push_str("</div>");
    html
}

/// `text`'s lines as HTML, a `<br>` between each two, each escaped with its spaces kept and its web
/// addresses links; blank lines at its end left out.
pub fn lines(text: &str) -> String {
    let mut html = String::with_capacity(text.len() * 2);
    for (index, line) in text.trim_end().split('\n').enumerate() {
        if index > 0 {
            html.push_str("<br>");
        }
        html.push_str(&line_to_html(line));
    }
    html
}

/// `document`, a message's HTML, as it goes inside another message: what its `<body>` holds,
/// after the `<style>` sheets of its head, which its look depends on; without its `<script>`s,
/// which no mail runs; and its `cid:` addresses written as the Content-IDs Ore sends its pictures
/// under ([`content_id::normalized`]). Linear in the document however it is crafted.
pub fn enclosable(document: &str) -> String {
    // ASCII lowercase keeps every byte where it was: offsets found in it hold in the document.
    let lower = document.to_ascii_lowercase();
    let body_open = find_tag(&lower, "<body", 0);
    let (head, body) = match body_open {
        Some(at) => {
            let start = lower[at..].find('>').map_or(document.len(), |end| at + end + 1);
            let end = lower.rfind("</body").filter(|&end| end >= start).unwrap_or(document.len());
            (0..at, start..end)
        }
        None => (0..0, 0..document.len()),
    };
    let mut out = String::with_capacity(document.len());
    for sheet in elements(&lower[head.clone()], "style") {
        out.push_str(&document[head.start + sheet.start..head.start + sheet.end]);
    }
    let mut copied = body.start;
    for script in elements(&lower[body.clone()], "script") {
        out.push_str(&cid_normalized(&document[copied..body.start + script.start]));
        copied = body.start + script.end;
    }
    out.push_str(&cid_normalized(&document[copied..body.end]));
    out
}

/// Where tag `open` (`<body`, say: lowercase, with its `<`) first starts in `lower` at or after
/// `from`, as a whole tag name.
fn find_tag(lower: &str, open: &str, from: usize) -> Option<usize> {
    let mut at = from;
    while let Some(found) = lower[at..].find(open) {
        let start = at + found;
        let after = lower.as_bytes().get(start + open.len());
        if after.is_none_or(|b| b.is_ascii_whitespace() || matches!(b, b'>' | b'/')) {
            return Some(start);
        }
        at = start + open.len();
    }
    None
}

/// The ranges of `lower` each `<name …>…</name>` element covers, its tags included, in order. One
/// left open runs to the end.
fn elements(lower: &str, name: &str) -> Vec<std::ops::Range<usize>> {
    let (open, close) = (format!("<{name}"), format!("</{name}"));
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(start) = find_tag(lower, &open, at) {
        let end = match lower[start..].find(&close) {
            Some(close_at) => {
                let close_at = start + close_at;
                lower[close_at..].find('>').map_or(lower.len(), |gt| close_at + gt + 1)
            }
            None => lower.len(),
        };
        found.push(start..end);
        at = end;
    }
    found
}

/// `html` with each `cid:` address written as the bare, lowercase Content-ID it names, where that
/// can be written in an address as it is.
fn cid_normalized(html: &str) -> String {
    let bytes = html.as_bytes();
    let mut out = String::with_capacity(html.len());
    let mut copied = 0;
    let mut index = 0;
    while let Some(offset) = memchr::memchr(b':', &bytes[index..]) {
        let colon = index + offset;
        index = colon + 1;
        if colon < 3 || !bytes[colon - 3..colon].eq_ignore_ascii_case(b"cid") {
            continue;
        }
        let length = bytes[index..]
            .iter()
            .position(|b| matches!(b, b'"' | b'\'' | b'<' | b'>' | b'(' | b')' | b' ' | b'\t' | b'\r' | b'\n'))
            .unwrap_or(bytes.len() - index);
        let url = &html[index..index + length];
        let id = content_id::referenced(&format!("cid:{url}")).into_iter().next();
        if let Some(id) = id.filter(|id| is_plain_id(id)) {
            out.push_str(&html[copied..colon - 3]);
            out.push_str("cid:");
            out.push_str(&id);
            copied = index + length;
        }
        index += length;
    }
    out.push_str(&html[copied..]);
    out
}

/// Whether a Content-ID can be written in a `cid:` address and a header as it is: printable ASCII,
/// no space, quote, bracket, parenthesis or percent sign.
pub(crate) fn is_plain_id(id: &str) -> bool {
    !id.is_empty()
        && id.bytes().all(|b| b.is_ascii_graphic() && !matches!(b, b'"' | b'\'' | b'<' | b'>' | b'(' | b')' | b'%'))
}

#[cfg(test)]
mod tests;
