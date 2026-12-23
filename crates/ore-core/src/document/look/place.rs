//! Where a page puts a box: how its content sits in it, and where it stands among the boxes around
//! it.

use super::length::{Length, Sides};

/// Which side a box's lines run up to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Side {
    /// The side its text starts from: the left, or the right for text that runs right to left.
    #[default]
    Start,
    Left,
    Center,
    Right,
    /// Both, the words of every line but the last spread to reach them.
    Both,
}

/// Where a box's content sits across it: its lines of text and pictures, and, when `boxes`, the
/// narrower boxes inside it too, as the HTML `align` attribute and `<center>` set them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Alignment {
    pub side: Side,
    pub boxes: bool,
}

/// Which way a box's content runs across it (CSS `direction`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Direction {
    #[default]
    LeftToRight,
    RightToLeft,
}

/// Where a table cell's content sits down it, or a picture or box down the line it stands in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum VerticalAlign {
    /// On the baseline of the text around it.
    Baseline,
    /// At the top of the cell or line.
    Top,
    #[default]
    Middle,
    /// Its middle on the baseline of the text around it (HTML's `align="middle"`).
    Centered,
    Bottom,
    /// Its top at the top of the text around it, or its bottom at that text's.
    TextTop,
    TextBottom,
    /// Lowered or raised as a subscript or a superscript is.
    Sub,
    Super,
    /// Its baseline so far above the text's, or below it when negative; a share is of the line's
    /// height.
    Raised(Length),
}

/// The side a box is set to, the lines after it flowing round it (CSS `float`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Float {
    Left,
    Right,
}

/// Which boxes set to a side a box starts below rather than beside (CSS `clear`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Clear {
    #[default]
    Nothing,
    Left,
    Right,
    Both,
}

/// A box placed by coordinates (CSS `position`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Position {
    pub from: Anchor,
    /// How far each of its sides is from that side of what it is placed by, where the page says.
    pub inset: Sides<Option<Length>>,
    /// Over boxes of a lower layer and under those of a higher one, whichever comes later.
    pub layer: Option<i16>,
}

/// What a [`Position`] places a box by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Anchor {
    /// Where it would stand anyway, its room kept there.
    #[default]
    Itself,
    /// The nearest box around it that is placed itself, or the page, taking no room where it was.
    Around,
}

/// What becomes of content larger than its box (CSS `overflow`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Overflow {
    #[default]
    Shows,
    Hidden,
    Scrolls,
}

/// Whether a box's sizes measure what it holds alone, as CSS starts out, or its padding and frame
/// lines too (CSS `box-sizing`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Sizing {
    #[default]
    Content,
    Border,
}

/// What a box asks for as one of a flexible row's (CSS `flex`), or of a grid's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Share {
    /// Its part of the room the row leaves over, in hundredths.
    pub grow: u16,
    /// Its part of what the row lacks, in hundredths.
    pub shrink: u16,
    /// How long it is along the row before either: its own size where `None`.
    pub basis: Option<Length>,
    /// Where it sits across the row when it says so itself.
    pub cross: Option<Cross>,
    /// Before boxes of a higher order, whichever comes first in the page.
    pub order: i16,
    /// The grid's columns and rows it is on.
    pub column: Tracks,
    pub row: Tracks,
}

impl Default for Share {
    fn default() -> Self {
        Self {
            grow: 0,
            shrink: 100,
            basis: None,
            cross: None,
            order: 0,
            column: Tracks::default(),
            row: Tracks::default(),
        }
    }
}

/// The columns or rows of a grid a box is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Tracks {
    /// The line it starts at, counted from 1, or back from the grid's last when negative: the next
    /// free place where `None`.
    pub from: Option<i16>,
    /// How many it covers, at least 1.
    pub span: u16,
}

impl Default for Tracks {
    fn default() -> Self {
        Self { from: None, span: 1 }
    }
}

/// Where a row's boxes sit along it, with the room they leave.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Justify {
    #[default]
    Start,
    Center,
    End,
    /// The room between the boxes, none at the ends.
    Between,
    /// The room around each box.
    Around,
    /// The same room between every box and at the ends.
    Evenly,
}

/// Where a row's boxes sit across it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Cross {
    /// As tall as the row.
    #[default]
    Stretch,
    Start,
    Center,
    End,
    /// Their first lines of text on one baseline.
    Baseline,
}
