//! Message bodies as the reader shows them: a [`Document`] read from the body's HTML, or from its
//! plain text when it has none.
//!
//! The HTML comes from whoever sent the message, so it is read, not run: the document keeps the
//! page's structure (paragraphs, headings, lists, quotes, tables, pictures), its emphasis and its
//! design (the boxes its styles draw, their colours, room and widths, and how its text is set),
//! and leaves out its scripts and anything hidden. Every reader here is linear in the length of
//! what it reads, however that is crafted, and nests boxes, quotes, lists and tables at most
//! [`MAX_NESTING`] deep.
//!
//! A page the person copied words out of is read for its pictures alone ([`copied_pictures`]).
//!
//! The page itself, as its sender laid it out, is made safe ([`safe`]) for another message to enclose
//! ([`enclosed`]), or for a web view to show ([`original`]). A draft's is read back into what the composer writes one from ([`taken_up`]).

mod copied;
mod css;
mod enclosed;
mod flow;
mod history;
mod html;
mod original;
mod plain;
mod safe;
mod taken_up;
mod tree;

use ore_core::{Body, Content, Document};

pub use copied::{copied_pictures, picture_source};
pub(crate) use enclosed::{Enclosed, enclosed};
pub use original::{Original, original};
pub use taken_up::taken_up;

/// The deepest boxes, rows, quotes, lists and tables nest; deeper ones are read as lines of their
/// parent. Mail laid out in tables nests a dozen deep.
pub const MAX_NESTING: usize = 32;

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
pub(crate) mod tests;
