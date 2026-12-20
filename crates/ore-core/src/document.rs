//! A message body as the reader shows it: blocks of styled text with links, lists, quotes,
//! tables and pictures, in the boxes the sender designed their page with.
//!
//! Mail is written by anyone who can send it, so a document can only say what is safe to show:
//! a link is a web, mail or phone address ([`Href`]), a picture is a part of the message, bytes
//! written into it, or a picture on the web that loads only once the person allows it
//! ([`ImageSource`]). The page's design is values ([`look`]): the colours, room, frames, widths and
//! alignment of its boxes and the colour and size of its text, drawn inside the body's own area.
//! Nothing in a document runs, loads by itself or restyles the app, and what the page leaves
//! unset is Ore's to decide: the reader's type, size and ink.

mod fresh;
mod layout;
mod link;
pub mod look;
mod markdown;
mod phone;
mod table;
mod web;

use std::ops::Range;
use std::sync::Arc;

pub use fresh::{Fresh, fresh};
pub use layout::{Approximation, Approximations, Layout, LayoutChoice};
pub use link::{Destination, Href, LinkCheck, LinkRisk};
pub use look::{
    Alignment, Backdrop, BackdropFit, Border, Case, Color, ColorScheme, Length, LineHeight, Look, Margin, Px, Side,
    Sides, Space, TextSize, Tracking, VerticalAlign,
};
pub use markdown::{markdown, plain};
pub use phone::phone_numbers;
pub use table::{Cell, ColumnWidth, MAX_SPAN, Placed, Table};
pub use web::web_addresses;

/// A body's blocks, top to bottom, and where its pictures come from, as a window reads them.
///
/// A page that says it reads in both colour schemes (CSS `color-scheme: light dark`) styles itself
/// for each, so a light window and a dark one read it apart: a document is the page as a light
/// window reads it, and [`Document::in_window`] gives the reading of either. A picture has the same
/// [`SourceId`] in every reading of its page.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Document {
    pub blocks: Vec<Block>,
    /// Each picture's source once, however often the body shows it: a picture shown twice is
    /// loaded once.
    sources: Vec<ImageSource>,
    /// See [`Document::color_scheme`].
    scheme: Option<ColorScheme>,
    /// How a dark window reads the page, where that is not as this reading is.
    dark: Option<Box<Document>>,
    /// See [`Document::approximations`].
    approximations: Approximations,
}

impl Document {
    /// `blocks`, whose pictures are in `sources` at their [`Image::source`] and boxes'
    /// [`Backdrop::source`]: a page that says nothing of the colour schemes it reads in.
    pub fn new(blocks: Vec<Block>, sources: Vec<ImageSource>) -> Self {
        let mut coloured = false;
        visit(&blocks, &mut |block| coloured |= block.colours());
        let scheme = coloured.then_some(ColorScheme::Light);
        Self { blocks, sources, scheme, dark: None, approximations: Approximations::default() }
    }

    /// The page, whose drawing comes near it in `approximations`.
    pub fn approximating(self, approximations: Approximations) -> Self {
        Self { approximations, ..self }
    }

    /// The page read in `scheme`, a colour scheme it says it reads in: drawn on that scheme's
    /// canvas, whether it sets colours of its own or leaves them to it.
    pub fn drawn_in(self, scheme: ColorScheme) -> Self {
        Self { scheme: Some(scheme), ..self }
    }

    /// The page as a light window reads it, and as `dark`, a dark window does, where that
    /// differs. `dark` was read on from this reading's sources, its own list starting with them,
    /// so a picture has one id in both; each keeps the whole list, and what drawing either comes
    /// near.
    pub fn with_dark(mut self, mut dark: Document) -> Self {
        debug_assert!(dark.sources.starts_with(&self.sources), "a dark reading names pictures as the light one does");
        self.sources.clone_from(&dark.sources);
        self.approximations = self.approximations.union(dark.approximations);
        dark.approximations = self.approximations;
        self.dark = Some(Box::new(dark));
        self
    }

    /// The page as a window in the `window` colour scheme reads it.
    pub fn in_window(&self, window: ColorScheme) -> &Document {
        match (window, &self.dark) {
            (ColorScheme::Dark, Some(dark)) => dark,
            _ => self,
        }
    }

    /// The colour scheme the page is drawn in: the one it says it reads in that suits the window
    /// reading it, else light where it sets colours of its own without saying (a box's fill or
    /// frame, a picture behind one, or its text's colour), as mail designed on the white page it
    /// is written on does. `None` for a page that sets no colour and says nothing: it reads alike
    /// on any canvas, and takes the reader's.
    pub fn color_scheme(&self) -> Option<ColorScheme> {
        self.scheme
    }

    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }

    /// What drawing the page comes near rather than lays out as a browser does, in either reading
    /// of it: none for a page drawn as it asks, and for one Ore wrote itself.
    pub fn approximations(&self) -> Approximations {
        self.approximations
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

    /// Every picture, in reading order; pictures behind boxes are their boxes' [`Look::backdrop`].
    pub fn images(&self) -> Vec<&Image> {
        fn collect<'a>(blocks: &'a [Block], images: &mut Vec<&'a Image>) {
            for block in blocks {
                match block {
                    Block::Image(image) => images.push(image),
                    Block::Paragraph(text) | Block::Preformatted(text) | Block::Heading(Heading { text, .. }) => {
                        let (mut pi, mut bi) = (0, 0);
                        while pi < text.pictures.len() || bi < text.boxes.len() {
                            let p_at = text.pictures.get(pi).map_or(usize::MAX, |p| p.at);
                            let b_at = text.boxes.get(bi).map_or(usize::MAX, |b| b.at);
                            if p_at <= b_at {
                                images.push(&text.pictures[pi].image);
                                pi += 1;
                            } else {
                                collect(&text.boxes[bi].frame.blocks, images);
                                bi += 1;
                            }
                        }
                    }
                    // A line's pictures and boxes in the order they stand in it.
                    Block::Inline(atoms) => atoms.iter().for_each(|atom| match atom {
                        Atom::Image(image) => images.push(image),
                        Atom::Frame(frame) => collect(&frame.blocks, images),
                    }),
                    block => each_inner(block, &mut |inner| collect(inner, images)),
                }
            }
        }
        let mut images = Vec::new();
        collect(&self.blocks, &mut images);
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

/// Calls `f` with every block in reading order, those inside quotes, lists, tables and boxes
/// included.
fn visit<'a>(blocks: &'a [Block], f: &mut impl FnMut(&'a Block)) {
    for block in blocks {
        f(block);
        each_inner(block, &mut |inner| visit(inner, f));
    }
}

/// Calls `f` with each run of blocks right inside `block`, in reading order.
fn each_inner<'a>(block: &'a Block, f: &mut impl FnMut(&'a [Block])) {
    match block {
        Block::Quote(inner) => f(inner),
        Block::List(list) => list.items.iter().for_each(|item| f(item)),
        Block::Table(table) => table.rows.iter().flatten().for_each(|cell| f(&cell.blocks)),
        Block::Frame(frame) => f(&frame.blocks),
        Block::Row(row) => row.items.iter().for_each(|item| f(&item.blocks)),
        Block::Inline(atoms) => atoms.iter().for_each(|atom| match atom {
            Atom::Frame(frame) => f(&frame.blocks),
            Atom::Image(_) => {}
        }),
        Block::Paragraph(text) | Block::Preformatted(text) | Block::Heading(Heading { text, .. }) => {
            text.boxes.iter().for_each(|b| f(&b.frame.blocks));
        }
        Block::Image(_) | Block::Rule | Block::Space(_) => {}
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
    /// Pictures and small boxes set in a line of text, side by side, wrapping onto more rows when
    /// they don't fit across.
    Inline(Vec<Atom>),
    /// A picture on lines of its own.
    Image(Image),
    /// A line across the page.
    Rule,
    /// A box the page drew around blocks.
    Frame(Frame),
    /// Boxes side by side.
    Row(Row),
    /// Room between the blocks around it.
    Space(Space),
}

impl Block {
    /// Whether this block itself sets a colour: not counting the blocks inside it.
    fn colours(&self) -> bool {
        let text = |text: &Text| {
            text.styles.iter().any(|styled| styled.style.colours())
                || text.pictures.iter().any(|picture| picture.image.look.colours())
                || text.boxes.iter().any(|b| b.frame.look.colours())
        };
        match self {
            Self::Paragraph(content) | Self::Preformatted(content) | Self::Heading(Heading { text: content, .. }) => {
                text(content)
            }
            Self::Table(table) => table.look.colours() || table.rows.iter().flatten().any(|cell| cell.look.colours()),
            Self::Frame(frame) => frame.look.colours(),
            Self::Row(row) => row.look.colours() || row.items.iter().any(|item| item.look.colours()),
            Self::Inline(atoms) => atoms.iter().any(|atom| match atom {
                Atom::Image(image) => image.look.colours(),
                Atom::Frame(frame) => frame.look.colours(),
            }),
            Self::Image(image) => image.look.colours(),
            Self::Quote(_) | Self::List(_) | Self::Rule | Self::Space(_) => false,
        }
    }
}

/// A box the page drew around its blocks: how it looks, where pressing it goes when the whole
/// box is a link (a button), and where it sits in a line of text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Frame {
    pub look: Look,
    pub blocks: Vec<Block>,
    pub link: Option<Href>,
    pub vertical: Option<VerticalAlign>,
}

/// Boxes side by side, as a page lays them out in a flexible row.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Row {
    pub look: Look,
    pub items: Vec<Frame>,
    /// Onto more rows when they don't fit across.
    pub wrap: bool,
    pub justify: Justify,
    pub cross: Cross,
    /// The room between items.
    pub gap: Px,
}

/// Where a row's items sit along it, with the room they leave.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Justify {
    #[default]
    Start,
    Center,
    End,
    /// The room between the items, none at the ends.
    Between,
    /// The room around each item.
    Around,
    /// The same room between every item and at the ends.
    Evenly,
}

/// Where a row's items sit across it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Cross {
    /// As tall as the row.
    #[default]
    Stretch,
    Start,
    Center,
    End,
}

/// What sits in a line of text that is not text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Atom {
    Image(Image),
    /// A box as wide as its content, such as a button.
    Frame(Frame),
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

/// Text with its styled runs, its links and the pictures standing among its words. Every range is
/// a non-empty run of whole characters of the text; links don't overlap; a picture stands before a
/// character's start or at the end. [`Text::new`] and [`Text::with_pictures`] keep it so, whatever
/// they are handed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Text {
    content: String,
    styles: Vec<Styled>,
    links: Vec<LinkSpan>,
    /// By where they stand, in the order the page set them.
    pictures: Vec<TextPicture>,
    /// Inline boxes (`display: inline-block`) standing among its words, by where they stand.
    boxes: Vec<TextBox>,
    /// The runs its lines may not break inside, each kept on one line as its page set it
    /// (`white-space: nowrap`), by where they start. Its lines may still break between two that
    /// meet.
    unbroken: Vec<Range<usize>>,
}

impl Text {
    /// `content` with `styles` and `links`, dropping any range that is empty, runs past the text
    /// or cuts a character, and any link that overlaps the one before it.
    pub fn new(content: String, mut styles: Vec<Styled>, mut links: Vec<LinkSpan>) -> Self {
        styles.retain(|styled| fits(&content, &styled.range) && !styled.style.is_plain());
        styles.sort_by_key(|styled| styled.range.start);
        links.retain(|link| fits(&content, &link.range));
        links.sort_by_key(|link| link.range.start);
        let mut end = 0;
        links.retain(|link| {
            let apart = link.range.start >= end;
            if apart {
                end = link.range.end;
            }
            apart
        });
        Self { content, styles, links, pictures: Vec::new(), boxes: Vec::new(), unbroken: Vec::new() }
    }

    /// Text in no style and with no links.
    pub fn plain(content: impl Into<String>) -> Self {
        Self {
            content: content.into(),
            styles: Vec::new(),
            links: Vec::new(),
            pictures: Vec::new(),
            boxes: Vec::new(),
            unbroken: Vec::new(),
        }
    }

    /// This text with `pictures` standing among its words, dropping any that stands past its end
    /// or inside a character.
    pub fn with_pictures(mut self, mut pictures: Vec<TextPicture>) -> Self {
        pictures.retain(|picture| self.content.is_char_boundary(picture.at));
        pictures.sort_by_key(|picture| picture.at);
        self.pictures = pictures;
        self
    }

    /// This text with `boxes` standing among its words, dropping any that stands past its end
    /// or inside a character.
    pub fn with_boxes(mut self, mut boxes: Vec<TextBox>) -> Self {
        boxes.retain(|b| self.content.is_char_boundary(b.at));
        boxes.sort_by_key(|b| b.at);
        self.boxes = boxes;
        self
    }

    /// This text with its lines kept from breaking inside each of `runs`, dropping any that is
    /// empty, runs past its end or cuts a character.
    pub fn with_unbroken(mut self, mut runs: Vec<Range<usize>>) -> Self {
        runs.retain(|run| fits(&self.content, run));
        runs.sort_by_key(|run| run.start);
        self.unbroken = runs;
        self
    }

    /// The text of byte `range`, whole characters of it: its runs, links, pictures, boxes and
    /// unbroken runs within it, any that crosses either end cut there. A picture or box at
    /// `range.end` stands before the character there, so it is the next slice's, unless the text
    /// ends there.
    pub fn slice(&self, range: Range<usize>) -> Text {
        let end = range.end.min(self.content.len());
        let start = range.start.min(end);
        let within = |over: &Range<usize>| over.start.clamp(start, end) - start..over.end.clamp(start, end) - start;
        let styles = self.styles.iter().map(|styled| Styled { range: within(&styled.range), style: styled.style });
        let links = self.links.iter().map(|link| LinkSpan { range: within(&link.range), href: link.href.clone() });
        let last = end == self.content.len();
        let pictures = self
            .pictures
            .iter()
            .filter(|picture| (start..end).contains(&picture.at) || last && picture.at == end)
            .map(|picture| TextPicture { at: picture.at - start, image: picture.image.clone() });
        let boxes = self
            .boxes
            .iter()
            .filter(|b| (start..end).contains(&b.at) || last && b.at == end)
            .map(|b| TextBox { at: b.at - start, frame: b.frame.clone() });
        Text::new(self.content[start..end].to_owned(), styles.collect(), links.collect())
            .with_pictures(pictures.collect())
            .with_boxes(boxes.collect())
            .with_unbroken(self.unbroken.iter().map(within).collect())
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

    /// The pictures standing among its words, by where they stand.
    pub fn pictures(&self) -> &[TextPicture] {
        &self.pictures
    }

    /// The inline boxes standing among its words, by where they stand.
    pub fn boxes(&self) -> &[TextBox] {
        &self.boxes
    }

    /// The runs its lines may not break inside, by where they start.
    pub fn unbroken(&self) -> &[Range<usize>] {
        &self.unbroken
    }

    pub fn is_empty(&self) -> bool {
        self.content.is_empty()
    }
}

/// Whether `range` is a run of `content`: not empty, within it, and of whole characters.
fn fits(content: &str, range: &Range<usize>) -> bool {
    range.start < range.end
        && range.end <= content.len()
        && content.is_char_boundary(range.start)
        && content.is_char_boundary(range.end)
}

/// How a run of text is set. Each is its own choice: a run can be bold and italic at once. What
/// it leaves unset, the reader sets: its ink, its size, its lines.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    /// In a fixed-width font, as code is.
    pub code: bool,
    pub color: Option<Color>,
    /// Painted behind the run, as a highlighter marks text.
    pub background: Option<Color>,
    pub size: Option<TextSize>,
    /// How tall its lines are.
    pub line: Option<LineHeight>,
    /// The page took the line from under it: a link it set without one, as a button's label is.
    pub unlined: bool,
    /// Drawn in capitals or in lower case, as written where `None`.
    pub case: Option<Case>,
    /// Room between its letters other than the font's own.
    pub tracking: Option<Tracking>,
}

impl Style {
    pub fn is_plain(&self) -> bool {
        *self == Self::default()
    }

    /// Whether it sets a colour of its own.
    pub fn colours(&self) -> bool {
        self.color.is_some() || self.background.is_some()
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

/// A picture standing among a text's words, as a page sets an icon or a dot between links in a
/// line: before byte `at` of the text, or at its end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextPicture {
    pub at: usize,
    pub image: Image,
}

/// A small box standing among a text's words, as an inline badge or pill (`display: inline-block`):
/// before byte `at` of the text, or at its end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextBox {
    pub at: usize,
    pub frame: Frame,
}

/// A picture the body shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Image {
    /// Where its bytes are: one of the document's [`sources`](Document::sources).
    pub source: SourceId,
    /// What it shows, in words: read out by screen readers and shown while it can't be.
    pub alt: String,
    /// The width and height the page gave it.
    pub width: Option<Length>,
    pub height: Option<Px>,
    /// Where pressing it goes.
    pub link: Option<Href>,
    /// The box around the picture: its room, fill, frame and corners, and the room beside it. Its
    /// size is [`Self::width`] and [`Self::height`].
    pub look: Look,
    /// Where it sits in a line of text when the page says: on the line's baseline where `None`.
    pub vertical: Option<VerticalAlign>,
}

/// A picture's place in its document's [`sources`](Document::sources).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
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
