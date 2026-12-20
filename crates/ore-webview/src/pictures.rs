//! What Ore answers a page's web view with: the page itself, each of its pictures as the app has
//! it, and nothing else. A picture is served as the type its bytes are, never as the type the mail
//! or a server said; bytes that are no picture Ore knows are not served at all.

use ore_core::document::SourceId;

/// The page's pictures, as the app has them or fetches them. Asked for one on the UI thread; it
/// answers then or later, from any thread, so it never waits there.
pub trait Pictures: Send + Sync + 'static {
    /// Answers `answer` with picture `id` of the page, or drops it when the page shows none there:
    /// one not allowed to load, or that couldn't be.
    fn picture(&self, id: SourceId, answer: Answer);
}

/// What a request for a picture is answered with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Served {
    /// A picture, of the type its bytes are.
    Picture { mime_type: &'static str, bytes: Vec<u8> },
    /// Nothing there.
    Missing,
}

/// A web view's request for a picture, answered once: with the picture, or by dropping it, with
/// nothing.
pub struct Answer {
    send: Option<Box<dyn FnOnce(Served) + Send>>,
}

impl Answer {
    /// A request answered through `send`, once.
    pub fn new(send: impl FnOnce(Served) + Send + 'static) -> Self {
        Self { send: Some(Box::new(send)) }
    }

    /// Answers with the picture `bytes`: nothing when they are no picture Ore knows.
    pub fn picture(mut self, bytes: &[u8]) {
        if let Some(send) = self.send.take() {
            send(match picture_type(bytes) {
                Some(mime_type) => Served::Picture { mime_type, bytes: bytes.to_vec() },
                None => Served::Missing,
            });
        }
    }
}

impl Drop for Answer {
    fn drop(&mut self) {
        if let Some(send) = self.send.take() {
            send(Served::Missing);
        }
    }
}

/// The type of the picture `bytes` are, by how they start: `None` for any other bytes.
fn picture_type(bytes: &[u8]) -> Option<&'static str> {
    let starts = |prefix: &[u8]| bytes.starts_with(prefix);
    let at = |from: usize, what: &[u8]| bytes.get(from..from + what.len()) == Some(what);
    if starts(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if starts(b"\xff\xd8\xff") {
        Some("image/jpeg")
    } else if starts(b"GIF87a") || starts(b"GIF89a") {
        Some("image/gif")
    } else if starts(b"RIFF") && at(8, b"WEBP") {
        Some("image/webp")
    } else if at(4, b"ftyp") && (at(8, b"avif") || at(8, b"avis")) {
        Some("image/avif")
    } else if starts(b"BM") {
        Some("image/bmp")
    } else if starts(b"\0\0\x01\0") {
        Some("image/x-icon")
    } else if is_svg(bytes) {
        Some("image/svg+xml")
    } else {
        None
    }
}

/// Whether `bytes` are an SVG drawing: XML whose first element, in its first kilobyte, is `<svg>`.
fn is_svg(bytes: &[u8]) -> bool {
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(1024)]);
    let mut rest = head.trim_start_matches('\u{feff}').trim_start();
    // The XML declaration, comments and the drawing's doctype may come before it.
    while let Some(skipped) = prologue(rest) {
        let Some(skipped) = skipped else { return false };
        rest = rest[skipped..].trim_start();
    }
    rest.strip_prefix("<svg")
        .is_some_and(|after| after.starts_with(|c: char| c.is_ascii_whitespace() || c == '>' || c == '/'))
}

/// How long the piece of an SVG drawing's prologue `text` starts with is: `None` when it starts
/// with none, `Some(None)` when that piece doesn't end in it.
fn prologue(text: &str) -> Option<Option<usize>> {
    let pieces = [("<?", "?>"), ("<!--", "-->"), ("<!DOCTYPE svg", ">")];
    let (start, end) = pieces.into_iter().find(|(start, _)| text.starts_with(start))?;
    Some(text[start.len()..].find(end).map(|at| start.len() + at + end.len()))
}

/// What a request to Ore's origin is answered with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Reply {
    pub status: u16,
    /// What the body is; none when there is none.
    pub content_type: Option<String>,
    /// The policy the body is read under, for the page.
    pub policy: Option<String>,
    pub body: Vec<u8>,
}

impl Reply {
    /// The page's `html`, under `policy`.
    pub fn page(html: &str, policy: String) -> Self {
        Self {
            status: 200,
            content_type: Some("text/html; charset=utf-8".to_owned()),
            policy: Some(policy),
            body: html.as_bytes().to_vec(),
        }
    }

    /// Nothing there.
    pub fn missing() -> Self {
        Self { status: 404, content_type: None, policy: None, body: Vec::new() }
    }
}

impl From<Served> for Reply {
    fn from(served: Served) -> Self {
        match served {
            Served::Picture { mime_type, bytes } => {
                Self { status: 200, content_type: Some(mime_type.to_owned()), policy: None, body: bytes }
            }
            Served::Missing => Self::missing(),
        }
    }
}

#[cfg(test)]
mod tests;
