//! A message body as the reader shows it: blocks of styled text with links, lists, quotes,
//! tables and pictures.
//!
//! Mail is written by anyone who can send it, so a document can only say what is safe to show:
//! a link is a web, mail or phone address ([`Href`]), a picture is a part of the message, bytes
//! written into it, or a picture on the web that loads only once the person allows it
//! ([`ImageSource`]).
//! Nothing in a document runs, loads by itself or restyles the app: it has no scripts, no
//! colours, no fonts and no sizes beyond a picture's.

mod fresh;
mod link;
mod markdown;
mod phone;
mod web;

use std::ops::Range;
use std::sync::Arc;

pub use fresh::{Fresh, fresh};
pub use link::{Destination, Href, LinkCheck, LinkRisk};
pub use markdown::{markdown, plain};
pub use phone::phone_numbers;
pub use web::web_addresses;

/// A body's blocks, top to bottom, and where its pictures come from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Document {
    pub blocks: Vec<Block>,
    /// Each picture's source once, however often the body shows it: a picture shown twice is
    /// loaded once.
    sources: Vec<ImageSource>,
}

impl Document {
    /// `blocks`, whose pictures are in `sources` at their [`Image::source`].
    pub fn new(blocks: Vec<Block>, sources: Vec<ImageSource>) -> Self {
        Self { blocks, sources }
    }

    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }

    /// Where the pictures come from, each once: a [`SourceId`] is a place in this list.
    pub fn sources(&self) -> &[ImageSource] {
        &self.sources
    }

    /// Each source with the id its pictures name it by, in order.
    pub fn sources_with_ids(&self) -> impl Iterator<Item = (SourceId, &ImageSource)> {
        (0..).map(SourceId).zip(&self.sources)
    }

    /// Where picture `id` comes from; `None` when it names no source of this document, a picture
    /// that can't be shown.
    pub fn source(&self, id: SourceId) -> Option<&ImageSource> {
        self.sources.get(id.index())
    }

    /// Every picture, in reading order.
    pub fn images(&self) -> Vec<&Image> {
        let mut images = Vec::new();
        visit(&self.blocks, &mut |block| {
            if let Block::Images(row) = block {
                images.extend(row);
            }
        });
        images
    }

    /// Whether a picture is on the web: loading it tells its sender when and where the message is
    /// read, so it waits for the person's permission.
    pub fn has_remote_images(&self) -> bool {
        self.sources.iter().any(|source| matches!(source, ImageSource::Remote(_)))
    }

    /// How each link to `href` reads, in reading order: what the person took it for when they
    /// pressed it, which [`Href::risks`] compares with where it goes.
    pub fn link_texts(&self, href: &Href) -> Vec<&str> {
        let mut texts = Vec::new();
        visit(&self.blocks, &mut |block| {
            let text = match block {
                Block::Paragraph(text) | Block::Preformatted(text) | Block::Heading(Heading { text, .. }) => text,
                _ => return,
            };
            texts.extend(
                text.links.iter().filter(|link| &link.href == href).map(|link| &text.content[link.range.clone()]),
            );
        });
        texts
    }
}

/// Calls `f` with every block in reading order, those inside quotes, lists and tables included.
fn visit<'a>(blocks: &'a [Block], f: &mut impl FnMut(&'a Block)) {
    for block in blocks {
        f(block);
        match block {
            Block::Quote(inner) => visit(inner, f),
            Block::List(list) => list.items.iter().for_each(|item| visit(item, f)),
            Block::Table(table) => table.rows.iter().flatten().for_each(|cell| visit(&cell.blocks, f)),
            Block::Paragraph(_) | Block::Heading(_) | Block::Preformatted(_) | Block::Images(_) | Block::Rule => {}
        }
    }
}

/// One block of a document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    /// Lines of text: a line break inside it is a `\n`, a blank line two.
    Paragraph(Text),
    Heading(Heading),
    /// Text set as written in a fixed-width font: code, or a table drawn with characters.
    Preformatted(Text),
    /// What someone else wrote, quoted.
    Quote(Vec<Block>),
    List(List),
    Table(Table),
    /// Pictures side by side, wrapping onto more rows when they don't fit across.
    Images(Vec<Image>),
    /// A line across the page.
    Rule,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heading {
    /// 1, the largest, to 6.
    pub level: u8,
    pub text: Text,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct List {
    pub kind: ListKind,
    /// Each item's blocks.
    pub items: Vec<Vec<Block>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListKind {
    Bullets,
    /// Numbered from `start`.
    Numbers {
        start: u32,
    },
}

/// A table of data: rows of cells, a cell spanning one column or more.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Table {
    pub rows: Vec<Vec<Cell>>,
}

impl Table {
    /// The columns its widest row takes up.
    pub fn columns(&self) -> usize {
        self.rows.iter().map(|row| row.iter().map(|cell| usize::from(cell.span)).sum()).max().unwrap_or(0)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cell {
    pub blocks: Vec<Block>,
    /// A heading for its row or column.
    pub header: bool,
    /// How many columns it takes up, at least 1.
    pub span: u16,
}

/// Text with its styled runs and its links. Every range is a non-empty run of whole characters
/// of the text; links don't overlap. [`Text::new`] keeps it so, whatever it is handed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Text {
    content: String,
    styles: Vec<Styled>,
    links: Vec<LinkSpan>,
}

impl Text {
    /// `content` with `styles` and `links`, dropping any range that is empty, runs past the text
    /// or cuts a character, and any link that overlaps the one before it.
    pub fn new(content: String, mut styles: Vec<Styled>, mut links: Vec<LinkSpan>) -> Self {
        let fits = |range: &Range<usize>| {
            range.start < range.end
                && range.end <= content.len()
                && content.is_char_boundary(range.start)
                && content.is_char_boundary(range.end)
        };
        styles.retain(|styled| fits(&styled.range) && !styled.style.is_plain());
        styles.sort_by_key(|styled| styled.range.start);
        links.retain(|link| fits(&link.range));
        links.sort_by_key(|link| link.range.start);
        let mut end = 0;
        links.retain(|link| {
            let apart = link.range.start >= end;
            if apart {
                end = link.range.end;
            }
            apart
        });
        Self { content, styles, links }
    }

    /// Text in no style and with no links.
    pub fn plain(content: impl Into<String>) -> Self {
        Self { content: content.into(), styles: Vec::new(), links: Vec::new() }
    }

    pub fn content(&self) -> &str {
        &self.content
    }

    /// The runs set in a style other than plain, by where they start.
    pub fn styles(&self) -> &[Styled] {
        &self.styles
    }

    /// The links, by where they start.
    pub fn links(&self) -> &[LinkSpan] {
        &self.links
    }

    pub fn is_empty(&self) -> bool {
        self.content.is_empty()
    }
}

/// How a run of text is set. Each is its own choice: a run can be bold and italic at once.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    /// In a fixed-width font, as code is.
    pub code: bool,
}

impl Style {
    pub fn is_plain(&self) -> bool {
        *self == Self::default()
    }
}

/// A run of text in a style.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Styled {
    pub range: Range<usize>,
    pub style: Style,
}

/// A run of text that is a link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkSpan {
    pub range: Range<usize>,
    pub href: Href,
}

/// A picture the body shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    /// Where its bytes are: one of the document's [`sources`](Document::sources).
    pub source: SourceId,
    /// What it shows, in words: read out by screen readers and shown while it can't be.
    pub alt: String,
    /// The width and height the page gave it, in points.
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// Where pressing it goes.
    pub link: Option<Href>,
}

/// A picture's place in its document's [`sources`](Document::sources).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SourceId(pub u32);

impl SourceId {
    /// Its place in the list of sources.
    pub fn index(self) -> usize {
        // Lossless: Ore builds for 32- and 64-bit targets only.
        self.0 as usize
    }
}

/// Whether a message's pictures on the web load before the person asks for them. Loading one
/// tells the sender when and where the message was read, so the person allows it one message at a
/// time unless they choose otherwise: a conversation mixes senders, and allowing one says nothing
/// about the others.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum RemoteContent {
    /// Only once the person asks, a message at a time.
    #[default]
    Ask,
    /// In every message but those in Junk, where a picture loaded tells whoever sent it that the
    /// address is live and read.
    Load,
}

impl RemoteContent {
    /// Whether a message's pictures on the web load before the person asks, `in_junk` or not.
    pub fn loads_unasked(self, in_junk: bool) -> bool {
        match self {
            Self::Ask => false,
            Self::Load => !in_junk,
        }
    }
}

/// Where a picture's bytes are.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ImageSource {
    /// A part of the message, by its Content-ID: bare and in lowercase.
    Attached(String),
    /// Bytes written into the page itself (a `data:` URL).
    Embedded { mime_type: String, data: Arc<[u8]> },
    /// A picture on the web, always at an `https:` address.
    Remote(Href),
}

#[cfg(test)]
mod tests;
