//! What a page paints: colours, the frame lines round a box, and the pictures, blends of colour and
//! shadows it draws with them.

use super::super::SourceId;
use super::length::{Length, Px};

/// A colour the page set, its alpha included.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const WHITE: Self = Self::rgb(255, 255, 255);
    pub const BLACK: Self = Self::rgb(0, 0, 0);
    pub const CLEAR: Self = Self::rgba(0, 0, 0, 0);

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// Whether nothing of it shows.
    pub fn is_clear(self) -> bool {
        self.a == 0
    }
}

/// The colours a page is drawn in (CSS `color-scheme`): dark ink on a light canvas, or light ink
/// on a dark one. A page's colours were chosen for one of them, and read as designed only on it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ColorScheme {
    /// What mail is written on unless it says otherwise.
    #[default]
    Light,
    Dark,
}

/// How a frame line is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Line {
    #[default]
    Solid,
    Dashed,
    Dotted,
    /// Two lines with room between them.
    Double,
    /// Carved into the page, or raised from it: two shades of its colour.
    Groove,
    Ridge,
    /// The whole box sunk into the page, or raised from it: a shade a side.
    Inset,
    Outset,
}

/// What a frame line is drawn in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LineInk {
    /// The colour of the box's text.
    #[default]
    Text,
    /// The reader's own for lines: a frame or a line across the page that says no colour, such as
    /// `<table border="1">`.
    Reader,
    Of(Color),
}

/// One side's frame line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Border {
    pub width: Px,
    pub line: Line,
    pub ink: LineInk,
}

impl Border {
    /// A solid line, `width` pixels wide.
    pub fn solid(width: f32, ink: LineInk) -> Self {
        Self { width: Px::new(width), line: Line::Solid, ink }
    }

    pub fn shows(self) -> bool {
        !self.width.is_zero() && !matches!(self.ink, LineInk::Of(color) if color.is_clear())
    }
}

/// A shadow a box casts, or with `inset` one cast into it from its edges.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Shadow {
    pub right: Px,
    pub down: Px,
    pub blur: Px,
    /// How much larger than the box it is on every side.
    pub spread: Px,
    /// The colour of the box's text where `None`.
    pub color: Option<Color>,
    pub inset: bool,
}

/// A picture or a blend of colours painted behind a box, over its fill.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Layer {
    pub paint: Paint,
    pub size: LayerSize,
    /// Where it sits across and down the box: a share of the room the box leaves it, or so far in.
    pub at: [Length; 2],
    /// Whether it repeats across and down the box.
    pub repeats: [bool; 2],
}

impl Layer {
    /// `paint` as CSS starts out: at its own size from the box's top left, repeated over it.
    pub fn new(paint: Paint) -> Self {
        Self { paint, size: LayerSize::default(), at: [Length::ZERO; 2], repeats: [true; 2] }
    }
}

/// What a [`Layer`] paints.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Paint {
    /// One of the document's pictures.
    Picture(SourceId),
    Blend(Blend),
}

/// How large a [`Layer`] is painted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LayerSize {
    /// A picture at its own size, a blend over the whole box.
    #[default]
    Own,
    /// Over the whole box, cropped where it runs past.
    Cover,
    /// Whole, inside the box.
    Contain,
    /// So wide and so tall; a side left out keeps the picture's shape.
    Set([Option<Length>; 2]),
}

/// Colours that blend into one another (`linear-gradient()` and the like).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Blend {
    pub shape: BlendShape,
    /// From where it starts to where it ends.
    pub stops: Vec<Stop>,
    /// Whether its colours go on over and over, to either end of the box, rather than stay at its
    /// first and its last.
    pub repeats: bool,
}

/// The way a [`Blend`] runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BlendShape {
    /// Along a line at so many tenths of a degree clockwise from straight up.
    Along(i16),
    /// Along the line that runs into a corner, across the box's shape: right or left of it, below
    /// or above.
    Corner { right: bool, below: bool },
    /// Out from a point of the box to its farthest corner, a circle, or an oval of the box's shape.
    Out { from: [Length; 2], circle: bool },
    /// Around a point of the box, from so many tenths of a degree clockwise from straight up.
    Around { from: [Length; 2], angle: i16 },
}

/// One colour of a [`Blend`], and where it stands along it: spread evenly between its neighbours
/// where `None`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Stop {
    pub color: Color,
    pub at: Option<Length>,
}

/// How much of a box shows through, from 0 to 255, which is all of it (CSS `opacity`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Opacity(pub u8);

impl Opacity {
    pub const FULL: Self = Self(255);

    pub fn new(share: f32) -> Self {
        if share.is_finite() { Self((share.clamp(0.0, 1.0) * 255.0).round() as u8) } else { Self::FULL }
    }

    /// From 0 to 1.
    pub fn get(self) -> f32 {
        f32::from(self.0) / 255.0
    }
}

impl Default for Opacity {
    fn default() -> Self {
        Self::FULL
    }
}
