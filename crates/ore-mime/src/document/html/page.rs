//! The page itself, `<html>` and `<body>`: what they paint it on and the room they keep from its
//! edges ([`Canvas`]), and the document everything in it comes to.

use ore_core::document::{
    Anchor, Document, Extent, Frame, Length, Look, Margin, Overflow, Position, Px, Sides, Sizing,
};

use super::super::css::Declared;
use super::super::tree::Tag;
use super::boxes::{Container, Role};
use super::place::Inner;
use super::{Builder, Ends};

/// How wide a page is taken to be for the shares of it it keeps from its edges: as wide as mail is
/// designed.
const NOMINAL_WIDTH: f32 = 600.0;

impl Builder<'_> {
    /// Opens the page's root or its body, `declared` its styles, which arranges what it holds as
    /// `inner`: it paints the page, unless the one around it did, and is a box in it only for what
    /// else its styles draw.
    pub(super) fn open_page(&mut self, tag: &Tag, declared: &Declared, inner: Inner) -> Ends {
        let mut look = self.look(declared);
        if self.canvas.fill.is_none() && self.canvas.layers.is_empty() {
            self.canvas.fill = look.fill.take();
            self.canvas.layers = std::mem::take(&mut look.layers);
        }
        if tag.name == "html" {
            return Ends::Nothing;
        }
        let by = self.by(self.computed());
        let room = |side: Option<super::super::css::Dimension>| {
            side.map(|side| Px::new(side.length(by.scale).map_or(0.0, |side| side.of(NOMINAL_WIDTH))))
        };
        self.canvas.margin = Sides::of(declared.margin.map(room));
        fill_the_window(&mut look);
        // Room alone is the page's own.
        let padding = look.padding;
        let is_room = padding != Sides::default() && padding.to_array().into_iter().all(|side| side.fixed().is_some());
        if is_room && !(Look { padding: Sides::default(), ..look.clone() }).shows() {
            self.canvas.padding = padding.map(|side| Px::new(side.of(0.0)));
            look.padding = Sides::default();
        }
        self.align(&mut look);
        if look != Look::default() {
            self.open_own(Container::Frame(Role::Block, Frame { look, ..Frame::default() }));
        }
        if inner.is_container() {
            self.open_inner(inner, tag, declared, Look::default());
        }
        Ends::Nothing
    }

    /// The document, once its page is read whole.
    pub(super) fn finish(mut self) -> Document {
        while !self.open.is_empty() {
            self.close_last();
        }
        while !self.containers.is_empty() {
            self.close_container();
        }
        self.flush();
        let blocks = std::mem::take(&mut self.page.stack).finish((true, true)).blocks;
        Document::new(blocks, self.names.sources.clone())
            .on(self.canvas)
            .with_families(self.names.families.lists().to_vec())
            .approximating(self.approximations)
    }
}

/// Takes from the look of a page's body what only has it fill the window, which the page does as it
/// is.
fn fill_the_window(look: &mut Look) {
    look.margin.top = Margin::NONE;
    look.margin.bottom = Margin::NONE;
    (look.height, look.min_height, look.max_height) = (None, None, None);
    look.overflow = Overflow::Shows;
    look.position =
        look.position.filter(|position| *position != Position::default() && position.from == Anchor::Around);
    look.width = look.width.filter(|width| *width != Extent::Length(Length::FULL));
    for bound in [&mut look.min_width, &mut look.max_width] {
        *bound = bound.filter(|bound| *bound != Length::FULL);
    }
    if look.width.is_none() && look.max_width.is_none() {
        (look.margin.left, look.margin.right) = (Margin::NONE, Margin::NONE);
        look.sizing = Sizing::Content;
    }
    for side in [&mut look.margin.left, &mut look.margin.right] {
        // A length is in the room the page keeps from its edges.
        *side = if side.is_auto() { Margin::Auto } else { Margin::NONE };
    }
}
