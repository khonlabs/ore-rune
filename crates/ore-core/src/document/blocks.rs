//! What a document is made of, block by block: its text, and the boxes, rows, grids, lists, tables
//! and pictures the sender laid it out in.

use super::look::{Alignment, Cross, Justify, Length, Look, Px, Space, VerticalAlign};
use super::{Href, SourceId, Table, Text};

/// One block of a document.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Block {
    /// Lines of text, and the pictures and boxes standing in them: a line break inside it is a
    /// `\n`, a blank line two.
    Paragraph(Text),
    Heading(Heading),
    /// Text set as written in a fixed-width font: code, or a table drawn with characters.
    Preformatted(Text),
    /// What someone else wrote, quoted: a box where the page draws one round it.
    Quote(Frame),
    List(List),
    Table(Table),
    /// A picture on lines of its own.
    Image(Image),
    /// A line across the page.
    Rule,
    /// A box the page drew around blocks.
    Frame(Frame),
    /// Boxes side by side, or one under another, sharing the room.
    Flex(Flex),
    /// Boxes on a grid.
    Grid(Grid),
    /// Room between the blocks around it.
    Space(Space),
}

impl Block {
    /// `blocks` quoted, with no box of the page's round them.
    pub fn quote(blocks: Vec<Block>) -> Self {
        Self::Quote(Frame { blocks, ..Frame::default() })
    }

    /// The text of a paragraph, a heading or text set as written.
    pub fn text(&self) -> Option<&Text> {
        match self {
            Self::Paragraph(text) | Self::Preformatted(text) | Self::Heading(Heading { text, .. }) => Some(text),
            _ => None,
        }
    }

    /// The look of the box this block is, where it is one.
    pub fn look(&self) -> Option<&Look> {
        match self {
            Self::Quote(frame) | Self::Frame(frame) => Some(&frame.look),
            Self::List(list) => Some(&list.look),
            Self::Table(table) => Some(&table.look),
            Self::Image(image) => Some(&image.look),
            Self::Flex(flex) => Some(&flex.look),
            Self::Grid(grid) => Some(&grid.look),
            Self::Paragraph(_) | Self::Heading(_) | Self::Preformatted(_) | Self::Rule | Self::Space(_) => None,
        }
    }

    /// Whether this block itself sets a colour: not counting the blocks inside it. A quote's frame
    /// lines don't count, as mail programs draw one beside the history they quote.
    pub(super) fn colours(&self) -> bool {
        match self {
            Self::Paragraph(text) | Self::Preformatted(text) | Self::Heading(Heading { text, .. }) => {
                text.base().colours()
                    || text.styles().iter().any(|styled| styled.style.colours())
                    || text.boxes().iter().any(|boxed| boxed.look.colours())
                    || text.pictures().any(|image| image.look.colours())
                    || text.frames().any(|frame| frame.look.colours())
            }
            Self::Table(table) => table.look.colours() || table.rows.iter().flatten().any(|cell| cell.look.colours()),
            Self::Frame(frame) => frame.look.colours(),
            Self::Flex(Flex { look, items, .. }) | Self::Grid(Grid { look, items, .. }) => {
                look.colours() || items.iter().any(|item| item.look.colours())
            }
            Self::Image(image) => image.look.colours(),
            Self::List(List { look, items, .. }) => look.colours() || items.iter().any(|item| item.look.colours()),
            Self::Quote(Frame { look, .. }) => {
                look.fill.is_some() || !look.layers.is_empty() || !look.shadows.is_empty()
            }
            Self::Rule | Self::Space(_) => false,
        }
    }
}

/// Calls `f` with every block in reading order, those inside quotes, lists, tables and boxes
/// included.
pub(super) fn visit<'a>(blocks: &'a [Block], f: &mut impl FnMut(&'a Block)) {
    for block in blocks {
        f(block);
        each_inner(block, &mut |inner| visit(inner, f));
    }
}

/// Calls `f` with each run of blocks right inside `block`, in reading order.
fn each_inner<'a>(block: &'a Block, f: &mut impl FnMut(&'a [Block])) {
    match block {
        Block::Quote(frame) | Block::Frame(frame) => f(&frame.blocks),
        Block::List(list) => list.items.iter().for_each(|item| f(&item.blocks)),
        Block::Table(table) => {
            f(&table.caption);
            table.rows.iter().flatten().for_each(|cell| f(&cell.blocks));
        }
        Block::Flex(Flex { items, .. }) | Block::Grid(Grid { items, .. }) => {
            items.iter().for_each(|item| f(&item.blocks));
        }
        Block::Paragraph(text) | Block::Preformatted(text) | Block::Heading(Heading { text, .. }) => {
            text.frames().for_each(|frame| f(&frame.blocks));
        }
        Block::Image(_) | Block::Rule | Block::Space(_) => {}
    }
}

/// Adds every picture in `blocks` to `images`, in reading order.
pub(super) fn collect_images<'a>(blocks: &'a [Block], images: &mut Vec<&'a Image>) {
    for block in blocks {
        match block {
            Block::Image(image) => images.push(image),
            Block::Paragraph(text) | Block::Preformatted(text) | Block::Heading(Heading { text, .. }) => {
                for standing in text.atoms() {
                    match &standing.atom {
                        Atom::Image(image) => images.push(image),
                        Atom::Frame(frame) => collect_images(&frame.blocks, images),
                    }
                }
            }
            block => each_inner(block, &mut |inner| collect_images(inner, images)),
        }
    }
}

/// A box the page drew around its blocks: how it looks, where pressing it goes when the whole
/// box is a link (a button), and where it sits in a line of text.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Frame {
    pub look: Look,
    pub blocks: Vec<Block>,
    pub link: Option<Href>,
    /// Where it sits down the line it stands in: on the line's baseline where `None`.
    pub vertical: Option<VerticalAlign>,
}

/// Boxes along a line, across the page or down it, sharing the room it has (CSS `flex`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Flex {
    pub look: Look,
    /// One that is placed ([`Look::is_placed`]) takes no part in the line.
    pub items: Vec<Frame>,
    pub axis: Axis,
    /// From the end of the line to its start.
    pub reversed: bool,
    /// Onto more lines when they don't fit on one.
    pub wrap: bool,
    pub justify: Justify,
    pub cross: Cross,
    pub gap: Gap,
}

/// The way a [`Flex`] runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Axis {
    #[default]
    Across,
    Down,
}

/// The room between boxes beside one another and between those one under another.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Gap {
    pub across: Px,
    pub down: Px,
}

/// Boxes on a grid of columns and rows (CSS `grid`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Grid {
    pub look: Look,
    /// One that is placed ([`Look::is_placed`]) takes no part in the grid.
    pub items: Vec<Frame>,
    pub columns: Columns,
    /// The rows it names; those after them are as tall as what they hold.
    pub rows: Vec<Track>,
    /// Where its boxes sit across and down their places.
    pub across: Cross,
    pub down: Cross,
    pub gap: Gap,
}

/// The columns of a [`Grid`].
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Columns {
    Named(Vec<Track>),
    /// As many of one width as fit (`repeat(auto-fill, …)`), those left empty taking no room when
    /// `fit` (`auto-fit`).
    Repeated {
        track: Track,
        fit: bool,
    },
}

impl Default for Columns {
    fn default() -> Self {
        Self::Named(Vec::new())
    }
}

/// How large a grid's column or row is: as large as it asks to be at most, and at least.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Track {
    pub least: TrackSize,
    pub most: TrackSize,
}

impl From<TrackSize> for Track {
    fn from(size: TrackSize) -> Self {
        // A share of the room left is at least as large as what the track holds.
        let least = if matches!(size, TrackSize::Share(_)) { TrackSize::Content } else { size };
        Self { least, most: size }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TrackSize {
    /// As large as what it holds, and the room left over besides (`auto`).
    #[default]
    Content,
    Length(Length),
    /// A part of the room left over, in hundredths (`fr`).
    Share(u16),
    /// As large as the longest unbreakable run it holds (`min-content`).
    Least,
    /// As large as what it holds on one line (`max-content`).
    Most,
}

/// What sits in a line of text that is not text.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Atom {
    Image(Image),
    /// A box as wide as its content, such as a button.
    Frame(Frame),
}

impl Atom {
    pub fn look(&self) -> &Look {
        match self {
            Self::Image(image) => &image.look,
            Self::Frame(frame) => &frame.look,
        }
    }

    /// Where it sits down its line: on the baseline where `None`.
    pub fn vertical(&self) -> Option<VerticalAlign> {
        match self {
            Self::Image(image) => image.vertical,
            Self::Frame(frame) => frame.vertical,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Heading {
    /// 1, the largest, to 6.
    pub level: u8,
    pub text: Text,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct List {
    pub kind: ListKind,
    /// The box round its items, but for the room their markers stand in.
    pub look: Look,
    /// The room its markers stand in, before its items: a browser's or the reader's own where
    /// `None`.
    pub indent: Option<Length>,
    pub items: Vec<Item>,
}

/// One item of a [`List`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Item {
    /// The room above and below it, which meets that of the items beside it.
    pub above: Space,
    pub below: Space,
    pub look: Look,
    pub marker: Marker,
    /// Its marker stands at the start of its first line, rather than beside it.
    pub inside: bool,
    /// Its number, which those after it count on from: one after the item before it where `None`.
    pub number: Option<u32>,
    pub blocks: Vec<Block>,
}

impl Item {
    /// `blocks` behind the marker a list has where its page says nothing of it.
    pub fn new(blocks: Vec<Block>) -> Self {
        Self { blocks, ..Self::default() }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ListKind {
    #[default]
    Bullets,
    /// Numbered from `start`.
    Numbers { start: u32 },
}

/// What stands before an item of a list (CSS `list-style-type`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Marker {
    /// The list's own: a dot, or the item's number.
    #[default]
    Own,
    Nothing,
    Disc,
    Circle,
    Square,
    Decimal,
    LowerLetter,
    UpperLetter,
    LowerRoman,
    UpperRoman,
}

/// A picture the body shows.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Image {
    /// Where its bytes are: one of the document's [`sources`](super::Document::sources).
    pub source: SourceId,
    /// What it shows, in words: read out by screen readers and shown while it can't be.
    pub alt: String,
    /// The box around the picture, and how large it is: the picture's own size where it doesn't
    /// say.
    pub look: Look,
    /// How the picture fills a box of another shape.
    pub fit: PictureFit,
    /// Where pressing it goes.
    pub link: Option<Href>,
    /// Where it sits in a line of text when the page says: on the line's baseline where `None`.
    pub vertical: Option<VerticalAlign>,
}

/// How a picture fills its box where they differ in shape (CSS `object-fit`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PictureFit {
    /// Stretched to its shape.
    #[default]
    Fill,
    /// Whole, inside it.
    Contain,
    /// Over all of it, cropped where it runs past.
    Cover,
    /// At its own size, cropped where it runs past.
    Own,
}

impl Alignment {
    /// To `side`, the narrower boxes inside included.
    pub fn of_boxes(side: super::Side) -> Self {
        Self { side, boxes: true }
    }

    /// To `side`, lines of text and what stands in them alone.
    pub fn of_lines(side: super::Side) -> Self {
        Self { side, boxes: false }
    }
}
