//! What a layout asks of the text and pictures it places.

use ore_core::document::{FamilyId, Image, Weight};

/// How text and pictures measure: Rune's text engine, or a test's.
pub trait Measure {
    /// How far the typeface `font` shapes with first reaches.
    fn extents(&self, font: &Font) -> Extents;

    /// How far the typefaces that set those of `text`'s letters `font`'s own lacks reach above the
    /// baseline and below it: nothing where it lacks none. A line as tall as its typeface asks is as
    /// tall as these do, or the marks of one line of Thai would stand in the line above.
    fn fallbacks(&self, text: &str, font: &Font) -> [f32; 2];

    /// How wide `text`, a run with no line break in it, is in `font`, its spaces and the room
    /// between its letters included.
    fn advance(&self, text: &str, font: &Font) -> f32;

    /// Where a line of `text` may break, by byte: before each of these, in order, none of them the
    /// text's start or end.
    fn breaks(&self, text: &str) -> Vec<usize>;

    /// What `image` is by itself, once anything shows of it.
    fn picture(&self, image: &Image) -> Option<Own>;

    /// How tall the words standing in for `image` are where they have `width`.
    fn words(&self, image: &Image, width: f32) -> f32;
}

/// What a picture is by itself, where its page doesn't say how large to make it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Own {
    /// So wide and so tall, and of that shape however large it is made.
    Picture([f32; 2]),
    /// Words standing in for it, so wide on one line.
    Words(f32),
}

/// The face a run of text is drawn in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Font {
    /// The page's own list of typefaces, the reader's where `None`.
    pub family: Option<FamilyId>,
    /// Fixed-width, as code is, where the page names no typeface.
    pub code: bool,
    pub size: f32,
    pub weight: Weight,
    pub italic: bool,
    /// Room between its letters besides the font's own.
    pub tracking: f32,
}

/// How far a typeface reaches at one size, in points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Extents {
    /// Above the baseline, and below it.
    pub ascent: f32,
    pub descent: f32,
    /// The room its design leaves between lines.
    pub gap: f32,
    /// How tall its small letters are.
    pub x_height: f32,
}
