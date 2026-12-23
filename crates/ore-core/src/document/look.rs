//! How a page the sender designed looks: the colours, room, frames, sizes and places of its boxes,
//! and how its text is set.
//!
//! These are values read from the page, never instructions that run: a colour, a length or a side.
//! What the page leaves unset, the reader sets.

mod length;
mod paint;
mod place;
mod style;

pub use length::{Extent, Length, Margin, Px, READING, Sides, Space};
pub use paint::{
    Blend, BlendShape, Border, Color, ColorScheme, Layer, LayerSize, Line, LineInk, Opacity, Paint, Shadow, Stop,
};
pub use place::{
    Alignment, Anchor, Clear, Cross, Direction, Float, Justify, Overflow, Position, Share, Side, Sizing, Tracks,
    VerticalAlign,
};
pub use style::{Case, FamilyId, LineHeight, Split, Style, Weight};

/// How a box the page designed looks and takes room. What it leaves unset, a browser or the
/// reader decides. The room above and below a box in the page's flow is in the blocks around it
/// ([`Space`]), where margins have met; that of any other box (one set to a side, placed, in a row
/// or in a line of text) is in its own [`margin`](Self::margin).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Look {
    /// Where its content sits across it, when it sets that; inside boxes keep it until they set
    /// their own.
    pub alignment: Option<Alignment>,
    /// Which way its content runs across it, when it sets that, kept as its alignment is.
    pub direction: Option<Direction>,
    pub fill: Option<Color>,
    /// Painted over its fill, the first over the rest.
    pub layers: Vec<Layer>,
    pub border: Sides<Border>,
    /// Corner by corner: top left, top right, bottom right, bottom left.
    pub radius: [Length; 4],
    /// The first over the rest.
    pub shadows: Vec<Shadow>,
    pub opacity: Opacity,
    pub overflow: Overflow,
    pub padding: Sides<Length>,
    pub margin: Sides<Margin>,
    pub width: Option<Extent>,
    pub min_width: Option<Length>,
    pub max_width: Option<Length>,
    pub height: Option<Length>,
    pub min_height: Option<Length>,
    pub max_height: Option<Length>,
    pub sizing: Sizing,
    pub float: Option<Float>,
    pub clear: Clear,
    pub position: Option<Position>,
    /// What it asks for as one of a flexible row's boxes, or of a grid's.
    pub share: Share,
}

impl Look {
    /// Whether it draws or takes any room of its own, so it is a box rather than its content alone.
    pub fn shows(&self) -> bool {
        *self != Self { alignment: self.alignment, direction: self.direction, ..Self::default() }
    }

    /// Whether it draws anything: a fill, a picture, a frame line, a shadow.
    pub fn paints(&self) -> bool {
        self.fill.is_some_and(|fill| !fill.is_clear())
            || !self.layers.is_empty()
            || !self.shadows.is_empty()
            || self.border.to_array().into_iter().any(Border::shows)
    }

    /// Whether its frame line or padding keeps what is inside from the box's top edge, or it is
    /// apart from the page's flow, so the room above the first block stays inside it.
    pub fn closes_top(&self) -> bool {
        self.stands_apart() || !self.padding.top.is_zero() || !self.border.top.width.is_zero()
    }

    /// As [`Self::closes_top`], at the bottom edge, where a height of its own keeps it too.
    pub fn closes_bottom(&self) -> bool {
        self.stands_apart()
            || !self.padding.bottom.is_zero()
            || !self.border.bottom.width.is_zero()
            || self.height.is_some()
            || self.min_height.is_some_and(|height| !height.is_zero())
    }

    /// Whether it lays out what it holds apart from the page around it: boxes set to a side inside
    /// it stay inside it, and those outside stay out.
    pub fn stands_apart(&self) -> bool {
        self.float.is_some() || self.is_placed() || self.overflow != Overflow::Shows
    }

    /// Whether it is placed by coordinates, out of the page's flow.
    pub fn is_placed(&self) -> bool {
        self.position.is_some_and(|position| position.from == Anchor::Around)
    }

    /// Whether it stands in the page's flow: neither set to a side nor placed out of it.
    pub fn flows(&self) -> bool {
        self.float.is_none() && !self.is_placed()
    }

    /// Whether it sets colours of its own: a fill, a frame line's colour, a shadow, or a picture or
    /// blend of colours behind it.
    pub fn colours(&self) -> bool {
        self.fill.is_some()
            || !self.layers.is_empty()
            || !self.shadows.is_empty()
            || self.border.to_array().into_iter().any(|border| matches!(border.ink, LineInk::Of(_)))
    }
}

#[cfg(test)]
mod tests;
