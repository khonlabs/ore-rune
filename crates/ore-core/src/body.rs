/// A message's content, fetched apart from its header when it is first read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Body {
    /// The `text/plain` part, when there is one.
    pub text: Option<String>,
    /// The `text/html` part, when there is one. Shown in place of `text`.
    pub html: Option<String>,
    /// What the body says as plain text, for search and quoting: `text`, or the words of `html`.
    pub plain: String,
}

impl Body {
    /// A body of plain text alone.
    pub fn text(text: impl Into<String>) -> Self {
        let text = text.into();
        Self { plain: text.clone(), text: Some(text), html: None }
    }
}
