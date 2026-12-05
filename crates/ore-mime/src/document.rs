//! Message bodies as the reader shows them: a [`Document`] read from the body's HTML, or from its
//! plain text when it has none.
//!
//! The HTML comes from whoever sent the message, so it is read, not run: the document keeps the
//! page's structure (paragraphs, headings, lists, quotes, tables of data, pictures) and its
//! emphasis, and leaves out its scripts, styles and anything hidden. Every reader here is linear in
//! the length of what it reads, however that is crafted, and nests quotes, lists and tables at
//! most [`MAX_NESTING`] deep.

mod css;
mod flow;
mod html;
mod plain;
mod tokens;

use ore_core::{Body, Content, Document};

/// The deepest quotes, lists and tables nest; deeper ones are read as lines of their parent.
pub const MAX_NESTING: usize = 16;

/// The most columns a table of data has; a wider one is read as laying out its page.
pub const MAX_COLUMNS: usize = 12;

/// The most pictures a document loads, each source counted once; pictures from more sources than
/// that are left out, so a page can't make the reader fetch and decode without end.
pub const MAX_IMAGES: usize = 256;

/// What `body` shows: its HTML, else its plain text.
pub fn of_body(body: &Body) -> Document {
    match body.content() {
        Content::Html(html) => from_html(html),
        Content::Text(text) => from_text(text),
    }
}

pub fn from_html(html: &str) -> Document {
    html::document(html)
}

pub fn from_text(text: &str) -> Document {
    plain::document(text)
}

#[cfg(test)]
mod tests;
