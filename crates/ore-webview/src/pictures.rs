//! What Ore answers a page's web view with: the page itself, each of its pictures as the app has
//! it, and nothing else. Every answer is read only as what it says it is, and kept nowhere.

use ore_core::document::SourceId;

/// The page's pictures, as the app has them or fetches them. Asked for one on the UI thread; it
/// answers then or later, from any thread, so it never waits there.
pub trait Pictures: Send + Sync + 'static {
    /// Answers `answer` with picture `id` of the page, or drops it when the page shows none there:
    /// one not allowed to load, or that couldn't be.
    fn picture(&self, id: SourceId, answer: Answer);
}

/// A web view's request for a picture, answered once: with the picture, or by dropping it, with
/// nothing.
pub struct Answer {
    send: Option<Box<dyn FnOnce(Reply) + Send>>,
}

impl Answer {
    pub(crate) fn new(send: impl FnOnce(Reply) + Send + 'static) -> Self {
        Self { send: Some(Box::new(send)) }
    }

    /// Answers with the picture `bytes`, of the type `mime_type`: nothing when that isn't a
    /// picture's type.
    pub fn picture(mut self, mime_type: &str, bytes: &[u8]) {
        if let Some(send) = self.send.take() {
            send(Reply::picture(mime_type, bytes));
        }
    }
}

impl Drop for Answer {
    fn drop(&mut self) {
        if let Some(send) = self.send.take() {
            send(Reply::missing());
        }
    }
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

    /// The picture `bytes` of `mime_type`, or nothing when that isn't a picture's type, written
    /// plainly.
    pub fn picture(mime_type: &str, bytes: &[u8]) -> Self {
        let mime_type = mime_type.trim().to_ascii_lowercase();
        let plain = mime_type.strip_prefix("image/").is_some_and(|subtype| {
            !subtype.is_empty() && subtype.bytes().all(|b| b.is_ascii_alphanumeric() || b"+-.".contains(&b))
        });
        if !plain || bytes.is_empty() {
            return Self::missing();
        }
        Self { status: 200, content_type: Some(mime_type), policy: None, body: bytes.to_vec() }
    }

    /// Nothing there.
    pub fn missing() -> Self {
        Self { status: 404, content_type: None, policy: None, body: Vec::new() }
    }
}

#[cfg(test)]
mod tests;
