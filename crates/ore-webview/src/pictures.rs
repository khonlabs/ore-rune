//! What Ore answers a page's web view with: the page itself, each of its pictures as the app has
//! it, and nothing else. A picture is served as the type its bytes are, never as the type the mail
//! or a server said; bytes that are no picture Ore knows are not served at all.

use ore_core::document::SourceId;
use ore_core::picture::picture_type;

use crate::PageId;

/// The pages' pictures, as the app has them or fetches them. Asked for one on the UI thread; it
/// answers then or later, from any thread, so it never waits there.
pub trait Pictures: Send + Sync + 'static {
    /// Answers `answer` with picture `id` of `page`, or drops it when the page shows none there:
    /// one not allowed to load, or that couldn't be.
    fn picture(&self, page: PageId, id: SourceId, answer: Answer);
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
