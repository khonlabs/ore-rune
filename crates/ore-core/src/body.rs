use std::sync::Arc;

/// A message's content, fetched apart from its header when it is first read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Body {
    /// The `text/plain` part, when there is one.
    pub text: Option<String>,
    /// The `text/html` part, when there is one. Shown in place of `text`.
    pub html: Option<String>,
    /// What the body says as plain text, for search and quoting: `text`, or the words of `html`.
    pub plain: String,
    /// The pictures `html` shows from the message itself (`cid:`), with their bytes.
    pub images: Vec<InlineImage>,
}

impl Body {
    /// A body of plain text alone.
    pub fn text(text: impl Into<String>) -> Self {
        let text = text.into();
        Self { plain: text.clone(), text: Some(text), html: None, images: Vec::new() }
    }

    /// The picture with `content_id`, bare and in lowercase as a document names it.
    pub fn image(&self, content_id: &str) -> Option<&InlineImage> {
        self.images.iter().find(|image| image.content_id == content_id)
    }
}

/// A picture a message's HTML shows from among its own parts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InlineImage {
    /// The Content-ID the page shows it by: bare and in lowercase.
    pub content_id: String,
    pub mime_type: String,
    pub data: Arc<[u8]>,
}
