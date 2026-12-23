//! What a layout comes to: boxes, lines of text and pictures, each at its place.

use std::ops::Range;

use ore_core::document::{Border, Color, Href, Image, Look, Sides, Style, Text};

use crate::{Face, Font};

/// A page, or part of one, laid out.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout<'d> {
    /// How wide what it lays out reaches, past its room where it couldn't fit it, and how tall it
    /// is.
    pub size: [f32; 2],
    /// In the order they are drawn, each over those before it: the page's own, but for what it
    /// places over or under the rest.
    pub fragments: Vec<Fragment<'d>>,
}

/// One thing a page shows, at its place.
#[derive(Clone, Debug, PartialEq)]
pub struct Fragment<'d> {
    /// Its left and top, from those of the box it is in: the outer edge of its frame.
    pub at: [f32; 2],
    pub size: [f32; 2],
    pub shown: Shown<'d>,
    /// Where it is placed, the layer it is in.
    pub(crate) layer: Option<i16>,
}

impl<'d> Fragment<'d> {
    pub(crate) fn new(at: [f32; 2], size: [f32; 2], shown: Shown<'d>) -> Self {
        Self { at, size, shown, layer: None }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Shown<'d> {
    /// A box, and what is in it.
    Box(Boxed<'d>),
    /// Lines of text.
    Text(Lines<'d>),
    Picture(Pictured<'d>),
    /// A line across the page.
    Rule,
    /// The line beside what someone else wrote, as the reader draws one.
    QuoteLine,
    /// What stands before a list's item.
    Marker(Marked),
    /// One frame line cells of a table share, along the longer side of the fragment.
    Edge(Edge),
}

/// A box as drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct Boxed<'d> {
    pub look: &'d Look,
    /// Its frame: its look's, but for the sides where it goes on over another line, and none where
    /// it shares its frame with the cells around it, each line of which is an [`Edge`].
    pub border: Sides<Border>,
    /// Whether each side is the box's own, its corners drawn there: a box round a stretch of text
    /// goes on over the next line without them.
    pub ends: Sides<bool>,
    /// Where pressing it goes.
    pub link: Option<&'d Href>,
    /// Muted, as what someone else wrote is.
    pub quoted: bool,
    pub inside: Vec<Fragment<'d>>,
}

/// Lines of a block's text: all of them, or those that read as one text between what stands among
/// its words.
#[derive(Clone, Debug, PartialEq)]
pub struct Lines<'d> {
    pub text: &'d Text,
    /// What it is set in where it says nothing of itself.
    pub face: Face,
    /// Whether room parts it from the text before it as a blank line does, rather than the end of a
    /// line alone: what copying puts between the two.
    pub apart: bool,
    /// Which way its lines run.
    pub right_to_left: bool,
    pub lines: Vec<Line>,
}

impl Lines<'_> {
    /// The face a run of them in `style` is drawn in.
    pub fn font(&self, style: &Style) -> Font {
        self.face.font(style, &self.text.base())
    }
}

/// One line of text as it stands on the page.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// The text on it, the spaces that end it and take no room included, but no line break.
    pub range: Range<usize>,
    /// Whether it ends because it is full, where the text goes on, rather than at a line break or
    /// the text's end.
    pub wraps: bool,
    /// Where it starts across the block, and how wide it is.
    pub left: f32,
    pub width: f32,
    /// Where its top is, how far below it its baseline is, and how tall it is.
    pub top: f32,
    pub baseline: f32,
    pub height: f32,
    /// Room added to each space between its words, where it is spread to reach both sides.
    pub spread: f32,
    /// The room left in it for what is not text, in order.
    pub slots: Vec<Slot>,
}

/// Room in a line of text: the padding of a box round a stretch of it, or a picture or box standing
/// in it, a fragment of its own.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slot {
    /// Before which byte of the text it stands.
    pub at: usize,
    pub width: f32,
}

/// A picture as drawn: its box, and where in it the picture itself is.
#[derive(Clone, Debug, PartialEq)]
pub struct Pictured<'d> {
    pub image: &'d Image,
    /// The picture's own left, top, width and height, from its box's left and top: past the box where
    /// it is cropped.
    pub content: [f32; 4],
}

/// What stands before a list's item.
#[derive(Clone, Debug, PartialEq)]
pub struct Marked {
    /// A dot or a number, as text and copies have it.
    pub text: String,
    pub font: Font,
    /// How far below its top its baseline is.
    pub baseline: f32,
    /// The colour of its item's first words, where the page gives them one.
    pub color: Option<Color>,
}

/// A frame line cells of a table share.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edge {
    pub border: Border,
}
