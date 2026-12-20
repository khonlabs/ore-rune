//! The layout a message's body is shown in: drawn by Ore from its [`Document`], or the sender's
//! own page laid out as a browser lays it out.
//!
//! Ore draws most mail as well as a browser does, and in its own type and colours: conversations,
//! and designed mail built of the boxes, tables, rows and text a [`Document`] holds. Some pages lean
//! on what a drawing can only come near ([`Approximation`]): boxes placed over others, set beside
//! the text that flows round them or on a grid, fills that blend from one colour into another, or a
//! page too large for Ore to read whole. Such a page reads as its sender laid it out only in a
//! browser, so [`LayoutChoice::Automatic`] shows it [`Layout::Original`]. A reply stays drawn even
//! then: Ore trims the history it quotes ([`fresh`]), which a browser would show whole.

use super::{Document, fresh};

/// How a message's body is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Layout {
    /// Drawn by Ore from the body's [`Document`].
    Drawn,
    /// The sender's own page, laid out by a browser.
    Original,
}

/// The layout the person picked in Settings for every message, which they can still change for
/// one message at a time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LayoutChoice {
    /// [`Layout::Original`] for a page Ore's drawing would only come near, unless Ore trims history
    /// from it; [`Layout::Drawn`] for every other.
    #[default]
    Automatic,
    Original,
    Drawn,
}

impl LayoutChoice {
    /// The layout this choice shows `document` in, the reading of a body that has a page of its own
    /// and a system that can lay one out: any other body is drawn, whatever the choice.
    pub fn layout(self, document: &Document) -> Layout {
        match self {
            Self::Automatic if !document.approximations().is_empty() && !fresh(document).is_trimmed() => {
                Layout::Original
            }
            Self::Automatic | Self::Drawn => Layout::Drawn,
            Self::Original => Layout::Original,
        }
    }
}

/// What Ore's drawing of a page can only come near, which a browser lays out as the page asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Approximation {
    /// A box placed by coordinates (`position: absolute` or `fixed`), drawn where it stands in
    /// the page's flow instead.
    Positioned,
    /// A box set to one side with the page flowing round it (`float`, or a table or picture
    /// `align`ed left or right), drawn on lines of its own instead.
    Floated,
    /// Boxes set on a grid (`display: grid`), drawn one under another instead.
    Grid,
    /// A fill that blends from one colour into another (`linear-gradient()` and the like), left
    /// out.
    Gradient,
    /// Styles past the most a page's style sheets are matched against its elements, left out from
    /// there on.
    StylesCut,
    /// Boxes nested deeper than the most Ore draws inside one another, drawn as lines of the box
    /// around them.
    NestingCut,
    /// Pictures past the most one page loads, left out.
    PicturesCut,
}

impl Approximation {
    fn bit(self) -> u8 {
        1 << self as u8
    }
}

/// The kinds of [`Approximation`] a drawing of a page makes, each once; none for a page drawn as
/// a browser lays it out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Approximations(u8);

impl Approximations {
    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn contains(self, kind: Approximation) -> bool {
        self.0 & kind.bit() != 0
    }

    pub fn insert(&mut self, kind: Approximation) {
        self.0 |= kind.bit();
    }

    /// Those of `self` and those of `other`.
    pub fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

impl FromIterator<Approximation> for Approximations {
    fn from_iter<I: IntoIterator<Item = Approximation>>(kinds: I) -> Self {
        let mut set = Self::default();
        kinds.into_iter().for_each(|kind| set.insert(kind));
        set
    }
}

#[cfg(test)]
mod tests;
