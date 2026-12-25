//! The MIME tree of a message (RFC 2045, RFC 2046): parts, read without copying their bodies.

use std::borrow::Cow;

use memchr::memmem;

use crate::charset;
use crate::content_id;
use crate::flowed;
use crate::headers::{Headers, Params};
use crate::layout::{Leaf, Outline};
use crate::transfer::TransferEncoding;

/// Deepest nesting read. Real mail nests a few levels; a hostile message could nest thousands.
pub const MAX_DEPTH: usize = 24;
/// Most parts kept from one message, containers and leaves together. Real mail has a few dozen and
/// a digest a few hundred. Parts past it are dropped; those kept keep their ids.
pub const MAX_PARTS: usize = 1_000;

/// One node of a MIME tree, borrowing its body from the message's bytes.
#[derive(Clone, Debug)]
pub struct Part<'a> {
    /// IMAP's part path, "1" or "1.2"; empty for the root. What was packed in part "2" is "2-1",
    /// which no server knows.
    pub id: String,
    pub headers: Headers,
    /// `Content-Type`, `text/plain` when there is none, or none that says a type (RFC 2045 §5.2).
    pub content_type: Params,
    pub disposition: Option<Params>,
    /// The body, still transfer-encoded. Empty for a multipart, whose content is its children.
    pub body: Cow<'a, [u8]>,
    pub children: Vec<Part<'a>>,
}

/// What a leaf is on its own, wherever it sits. What a received message shows and lists depends on
/// the tree around its parts too: [`Layout`](crate::layout::Layout) decides that.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// A candidate for the message's text: `text/plain` or `text/html` not sent as an attachment.
    Body,
    /// An image the body shows by `cid:`, not listed as a file.
    Inline,
    /// A file to open or save: everything else, so no part is left with no way to see it.
    Attachment,
}

impl Role {
    pub fn of(mime_type: &str, disposition: Option<&str>, content_id: Option<&str>) -> Self {
        let mime_type = mime_type.to_ascii_lowercase();
        if disposition.is_some_and(|d| d.eq_ignore_ascii_case("attachment")) {
            Self::Attachment
        } else if mime_type == "text/plain" || mime_type == "text/html" {
            Self::Body
        } else if content_id.is_some() && is_inline_image(&mime_type) {
            Self::Inline
        } else {
            Self::Attachment
        }
    }
}

/// The name a part's `disposition` and `content_type` give it: `filename`, else `name`, else either
/// where the other belongs. One with nothing left once cleaned names nothing.
pub fn sent_filename<'p>(disposition: Option<&'p Params>, content_type: &'p Params) -> Option<&'p str> {
    let of_disposition = |name| disposition.and_then(|d| d.get(name));
    [of_disposition("filename"), content_type.get("name"), of_disposition("name"), content_type.get("filename")]
        .into_iter()
        .flatten()
        .find(|name| ore_core::filename::sanitized(name).is_some())
}

/// Whether a `cid:` reference may show a part of this type inside a message's body: an image, or
/// bytes labeled only as generic data, as some mailers send their inline images. Never HTML, XML
/// or anything else that could open as a page of its own. `mime_type` may carry parameters.
pub fn is_inline_image(mime_type: &str) -> bool {
    let essence = mime_type.split(';').next().unwrap_or_default().trim().to_ascii_lowercase();
    essence.starts_with("image/") || essence == "application/octet-stream"
}

/// The MIME tree of `source`, a whole message.
pub fn parse(source: &[u8]) -> Part<'_> {
    let mut budget = MAX_PARTS;
    parse_part(source, String::new(), 0, &mut budget)
}

/// The MIME tree of `source`, a message found inside a part of another, as the part `id` of that
/// one, `budget` parts at most.
pub(crate) fn parse_inside(source: &[u8], id: String, budget: &mut usize) -> Part<'static> {
    parse_part(source, id, 0, budget).into_owned()
}

impl<'a> Part<'a> {
    /// The type without parameters, in lowercase.
    pub fn mime_type(&self) -> &str {
        &self.content_type.value
    }

    pub fn is_multipart(&self) -> bool {
        self.mime_type().starts_with("multipart/")
    }

    pub fn charset(&self) -> Option<&str> {
        self.content_type.get("charset")
    }

    pub fn transfer_encoding(&self) -> TransferEncoding {
        TransferEncoding::from_header(self.headers.get("Content-Transfer-Encoding"))
    }

    /// The Content-ID without its brackets.
    pub fn content_id(&self) -> Option<&str> {
        self.headers.get("Content-ID").map(content_id::bare).filter(|id| !id.is_empty())
    }

    /// The sender's name for this part, as sent: it may hold bidi controls, line breaks or any
    /// length. Clean it with [`ore_core::filename::sanitized`] before showing or saving it.
    pub fn sent_filename(&self) -> Option<&str> {
        sent_filename(self.disposition.as_ref(), &self.content_type)
    }

    /// The body with its transfer encoding undone.
    pub fn decoded(&self) -> Cow<'_, [u8]> {
        self.transfer_encoding().decode(&self.body)
    }

    /// The size of [`decoded`](Self::decoded), counted rather than decoded where possible.
    pub fn decoded_len(&self) -> usize {
        self.transfer_encoding().decoded_len(&self.body)
    }

    /// The text of a `text/*` part, in its declared charset, its paragraphs whole ([`flowed`]).
    pub fn text(&self) -> Option<String> {
        let text = self.mime_type().starts_with("text/").then(|| charset::decode(&self.decoded(), self.charset()))?;
        Some(match flowed::Cut::of(&self.content_type) {
            Some(cut) => flowed::paragraphs(&text, cut),
            None => text,
        })
    }

    pub fn role(&self) -> Role {
        Role::of(self.mime_type(), self.disposition.as_ref().map(|d| d.value.as_str()), self.content_id())
    }

    /// The part's id as a store records it: the root of a single-part message is "1".
    pub fn part_id(&self) -> &str {
        if self.id.is_empty() { "1" } else { &self.id }
    }

    /// How many parts it is, containers and leaves together.
    pub(crate) fn count(&self) -> usize {
        1 + self.children.iter().map(Part::count).sum::<usize>()
    }

    /// The part with bytes of its own.
    fn into_owned(self) -> Part<'static> {
        Part {
            id: self.id,
            headers: self.headers,
            content_type: self.content_type,
            disposition: self.disposition,
            body: Cow::Owned(self.body.into_owned()),
            children: self.children.into_iter().map(Part::into_owned).collect(),
        }
    }

    /// Every leaf in document order.
    pub fn leaves(&self) -> Vec<&Self> {
        let mut leaves = Vec::new();
        self.collect_leaves(&mut leaves);
        leaves
    }

    fn collect_leaves<'p>(&'p self, leaves: &mut Vec<&'p Self>) {
        if self.is_multipart() {
            self.children.iter().for_each(|child| child.collect_leaves(leaves));
        } else {
            leaves.push(self);
        }
    }

    /// The tree below this part, for [`Layout`](crate::layout::Layout).
    pub fn outline(&self) -> Outline {
        if self.is_multipart() {
            return Outline::Multipart {
                subtype: self.mime_type().trim_start_matches("multipart/").to_owned(),
                start: self.content_type.get("start").map(str::to_owned),
                parts: self.children.iter().map(Part::outline).collect(),
            };
        }
        Outline::Leaf(Leaf::new(
            self.part_id(),
            self.mime_type(),
            self.disposition.as_ref().map(|d| d.value.as_str()),
            self.sent_filename(),
            self.content_id(),
            self.decoded_len(),
        ))
    }
}

fn parse_part<'a>(bytes: &'a [u8], id: String, depth: usize, budget: &mut usize) -> Part<'a> {
    *budget = budget.saturating_sub(1);
    let (header_end, body_start) = header_boundary(bytes);
    let headers = Headers::parse(&bytes[..header_end]);
    let content_type = Params::content_type(headers.get("Content-Type"));
    let disposition = headers.get("Content-Disposition").map(Params::parse);
    let body = &bytes[body_start..];
    if !content_type.value.starts_with("multipart/") {
        return Part { id, headers, content_type, disposition, body: body.into(), children: Vec::new() };
    }
    let mut children = Vec::new();
    if depth < MAX_DEPTH {
        let boundary = content_type.get("boundary").map(str::trim_end);
        let Some(boundary) = boundary.filter(|boundary| has_delimiter(body, boundary)) else {
            // Nothing says where its parts are: what it says is still there to read.
            return Part {
                id,
                headers,
                content_type: Params::content_type(None),
                disposition,
                body: body.into(),
                children,
            };
        };
        for (index, child) in split_multipart(body, boundary, *budget).into_iter().enumerate() {
            if *budget == 0 {
                break;
            }
            let child_id = if id.is_empty() { (index + 1).to_string() } else { format!("{id}.{}", index + 1) };
            children.push(parse_part(child, child_id, depth + 1, budget));
        }
    }
    // A container keeps no body: only leaves are decoded.
    Part { id, headers, content_type, disposition, body: Cow::default(), children }
}

/// Whether anything in a multipart's `body` may be a delimiter of its `boundary`.
fn has_delimiter(body: &[u8], boundary: &str) -> bool {
    memmem::find(body, format!("--{boundary}").as_bytes()).is_some()
}

/// Where a part's header block ends and its body starts, around the first empty line (CRLF CRLF or
/// LF LF). A part that starts with an empty line has no headers; one with no empty line has no
/// body.
pub fn header_boundary(bytes: &[u8]) -> (usize, usize) {
    match bytes {
        [b'\n', ..] => return (0, 1),
        [b'\r', b'\n', ..] => return (0, 2),
        _ => {}
    }
    let mut from = 0;
    while let Some(offset) = memchr::memchr(b'\n', &bytes[from..]) {
        let newline = from + offset;
        match &bytes[newline + 1..] {
            [b'\n', ..] => return (newline, newline + 2),
            [b'\r', b'\n', ..] => return (newline, newline + 3),
            _ => from = newline + 1,
        }
    }
    (bytes.len(), bytes.len())
}

/// A multipart body split at its `--boundary` delimiter lines (RFC 2046 §5.1.1), at most `limit`
/// parts. The line break before a delimiter belongs to the delimiter; a missing close delimiter
/// keeps what came after the last one. The preamble is dropped, and so is what follows a close
/// delimiter up to another delimiter: a script that gives an inner multipart its outer one's
/// boundary goes on after closing the inner one.
pub fn split_multipart<'a>(body: &'a [u8], boundary: &str, limit: usize) -> Vec<&'a [u8]> {
    let delimiter = format!("--{boundary}");
    let mut parts = Vec::new();
    let mut current: Option<usize> = None;
    let mut line_start = 0;
    while line_start < body.len() && parts.len() < limit {
        let line_end = memchr::memchr(b'\n', &body[line_start..]).map_or(body.len(), |offset| line_start + offset);
        let line = &body[line_start..line_end];
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if let Some(rest) = line.strip_prefix(delimiter.as_bytes()) {
            let closes = rest.starts_with(b"--");
            if closes || rest.iter().all(|&b| b == b' ' || b == b'\t') {
                if let Some(start) = current {
                    let end = body[..line_start].strip_suffix(b"\n").map_or(line_start, <[u8]>::len);
                    let end = body[..end].strip_suffix(b"\r").map_or(end, <[u8]>::len);
                    parts.push(&body[start..end.max(start)]);
                }
                current = (!closes).then_some((line_end + 1).min(body.len()));
            }
        }
        line_start = line_end + 1;
    }
    if let Some(start) = current.filter(|&start| start < body.len() && parts.len() < limit) {
        parts.push(&body[start..]);
    }
    parts
}

#[cfg(test)]
mod tests;
