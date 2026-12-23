//! A box: how wide and how tall it is, and what it draws round what is in it.

use ore_core::document::{Anchor, Extent, Frame, Href, Length, Look, Margin, Opacity, Overflow, Sides, Sizing};

use crate::engine::{Engine, Laid, Room, Setting};
use crate::floats::Beside;
use crate::thing::Thing;
use crate::{Boxed, Fragment, Shown};

/// How wide a box is that doesn't say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Want {
    /// As wide as its room.
    Fill,
    /// As wide as what is in it, and no wider than its room.
    Fit,
}

/// How large a box is made, from the outer edges of its frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Size {
    pub width: f32,
    /// As tall as its look and what is in it make it where `None`.
    pub height: Option<f32>,
}

/// What a box takes between its outer edge and what is in it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Edges {
    pub border: Sides<f32>,
    pub padding: Sides<f32>,
}

impl Edges {
    /// Those of `look`, in a room `width` wide.
    pub fn of(look: &Look, width: f32) -> Self {
        Self {
            border: look.border.map(|border| border.width.get().max(0.0)),
            padding: look.padding.map(|padding| padding.of(width).max(0.0)),
        }
    }

    pub fn left(&self) -> f32 {
        self.border.left + self.padding.left
    }

    pub fn top(&self) -> f32 {
        self.border.top + self.padding.top
    }

    pub fn across(&self) -> f32 {
        self.left() + self.border.right + self.padding.right
    }

    pub fn down(&self) -> f32 {
        self.top() + self.border.bottom + self.padding.bottom
    }
}

/// A box of a known width, before what is in it is laid out.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Case {
    pub edges: Edges,
    pub width: f32,
    /// How tall it is, where it is known.
    pub height: Option<f32>,
    /// How tall it is at least and at most.
    least: f32,
    most: f32,
}

impl Case {
    /// The box of `look` made `size`, in `room`.
    pub fn of(look: &Look, size: Size, room: Room) -> Self {
        Self::with(Edges::of(look, room.width), look, size, room)
    }

    /// As [`of`](Self::of), with `edges` of its own.
    pub fn with(edges: Edges, look: &Look, size: Size, room: Room) -> Self {
        let tall = |length: Option<Length>| {
            let length = length?;
            let height = length.fixed().or_else(|| room.height.map(|height| length.of(height)))?;
            Some(outer(height, look.sizing, edges.down()))
        };
        let least = tall(look.min_height).unwrap_or(0.0).max(edges.down());
        let most = tall(look.max_height).unwrap_or(f32::MAX).max(least);
        let height = size.height.or_else(|| tall(look.height).map(|height| height.clamp(least, most)));
        Self { edges, width: size.width, height, least, most }
    }

    /// The room in it.
    pub fn room(&self) -> Room {
        Room {
            width: (self.width - self.edges.across()).max(0.0),
            height: self.height.map(|height| (height - self.edges.down()).max(0.0)),
        }
    }

    /// How tall it is round something `content` tall.
    pub fn tall(&self, content: f32) -> f32 {
        self.height.unwrap_or_else(|| (content + self.edges.down()).clamp(self.least, self.most))
    }

    /// The least it holds down it, whatever is in it.
    pub fn least_inside(&self) -> f32 {
        (self.height.unwrap_or(self.least) - self.edges.down()).max(0.0)
    }
}

/// `length` of a box whose sizes are `sizing`, from the outer edges of its frame, which takes `edges`
/// with its padding.
pub(crate) fn outer(length: f32, sizing: Sizing, edges: f32) -> f32 {
    match sizing {
        Sizing::Content => length.max(0.0) + edges,
        Sizing::Border => length.max(edges),
    }
}

impl<'d> Engine<'d, '_> {
    /// How wide `thing` is in `room`, `free` of it left to it.
    pub fn width(&self, thing: Thing<'d>, room: Room, free: f32, want: Want) -> f32 {
        let look = thing.look();
        let free = free.max(0.0);
        if let Thing::Image(image) = thing {
            return self.picture_size(image, room, free).outer[0];
        }
        let edges = Edges::of(look, room.width).across();
        // A page wider than its room lets the widths it sets go.
        let give = |width: f32| if self.gives { width.min(free) } else { width };
        let across = |length: Length| give(outer(length.of(room.width), look.sizing, edges));
        let is_table = matches!(thing, Thing::Table(_));
        let width = match look.width {
            Some(Extent::Length(length)) => across(length),
            Some(Extent::Least) => self.asks(thing).least,
            Some(Extent::Most) => give(self.asks(thing).most),
            None if want == Want::Fill && !is_table => free,
            Some(Extent::Fit) | None => self.asks(thing).within(free),
        };
        let width = look.max_width.map_or(width, |most| width.min(across(most)));
        let width = look.min_width.map_or(width, |least| width.max(across(least))).max(edges);
        // A table is never narrower than the longest of what its cells can't break.
        if is_table { width.max(self.asks_inside(thing).least) } else { width }
    }

    /// `thing` made `size`, in `room`, the boxes set to a side `beside` it going round what is in it
    /// where it doesn't stand apart from them.
    pub fn lay(
        &self,
        thing: Thing<'d>,
        size: Size,
        room: Room,
        setting: Setting,
        beside: Option<Beside<'_>>,
    ) -> Laid<'d> {
        let look = thing.look();
        let inner = setting.within(thing.written());
        let mut laid = match thing {
            Thing::Frame(frame) => self.frame(frame, size, room, inner, beside),
            Thing::Quote(frame) => self.quote(frame, size, inner, beside),
            Thing::List(list) => self.list(list, size, room, inner, beside),
            Thing::Table(table) => self.table(table, size, room, inner),
            Thing::Image(image) => self.image(image, size, room),
            Thing::Flex(flex) => self.flex(flex, size, room, inner),
            Thing::Grid(grid) => self.grid(grid, size, room, inner),
        };
        if let Some(position) = look.position {
            let layer = position.layer.unwrap_or(0);
            laid.fragments.iter_mut().for_each(|fragment| fragment.layer = Some(layer));
            if position.from == Anchor::Itself {
                let inset = position.inset;
                let moved = |start: Option<Length>, end: Option<Length>, whole: f32| {
                    start.map(|start| start.of(whole)).or(end.map(|end| -end.of(whole))).unwrap_or(0.0)
                };
                let down = moved(inset.top, inset.bottom, room.height.unwrap_or(0.0));
                laid.shift([moved(inset.left, inset.right, room.width), down]);
            }
        }
        laid
    }

    fn frame(
        &self,
        frame: &'d Frame,
        size: Size,
        room: Room,
        setting: Setting,
        beside: Option<Beside<'_>>,
    ) -> Laid<'d> {
        let case = Case::of(&frame.look, size, room);
        let mut beside = beside;
        let inside = beside.as_mut().map(|beside| beside.moved([case.edges.left(), case.edges.top()]));
        let content = self.within(&frame.look, &frame.blocks, case.room(), setting, inside);
        let height = case.tall(content.size[1]);
        self.enclose(&frame.look, frame.link.as_ref(), &case, height, content)
    }

    /// What someone else wrote, beside the reader's own line.
    fn quote(&self, frame: &'d Frame, size: Size, setting: Setting, beside: Option<Beside<'_>>) -> Laid<'d> {
        let (line_width, indent) = self.quoting();
        let [left, line] = if setting.is_right_to_left() { [0.0, size.width - line_width] } else { [indent, 0.0] };
        let inner = Room { width: (size.width - indent).max(0.0), height: None };
        let mut beside = beside;
        let inside = beside.as_mut().map(|beside| beside.moved([left, 0.0]));
        let content = self.within(Thing::Quote(frame).look(), &frame.blocks, inner, setting, inside);
        let height = content.size[1];
        let mut laid = Laid::default();
        let size = [line_width, height];
        laid.add_aside(Laid::one(Fragment::new([0.0; 2], size, Shown::QuoteLine)), [line, 0.0]);
        laid.add(content, [left, 0.0]);
        laid.size = [inner.width + indent, height];
        let boxed = Boxed {
            look: &frame.look,
            border: Sides::default(),
            ends: Sides::all(true),
            link: None,
            quoted: true,
            inside: laid.fragments,
        };
        Laid { fragments: vec![Fragment::new([0.0; 2], laid.size, Shown::Box(boxed))], ..laid }
    }

    /// The box of `look` round `content`, made as `case` says and `height` tall.
    pub fn enclose(
        &self,
        look: &'d Look,
        link: Option<&'d Href>,
        case: &Case,
        height: f32,
        mut content: Laid<'d>,
    ) -> Laid<'d> {
        let edges = &case.edges;
        let mut laid = Laid { size: [case.width, height], ..Laid::default() };
        if look.position.is_some() {
            self.settle(&mut content, edges, laid.size);
        }
        laid.add(content, [edges.left(), edges.top()]);
        if look.overflow != Overflow::Shows {
            // The lines of what is cut to its box aren't the lines around it.
            laid.last = None;
        }
        let changes = look.overflow != Overflow::Shows || look.opacity != Opacity::FULL;
        let shows = look.paints() || changes && !laid.fragments.is_empty();
        if !shows && link.is_none() {
            return laid;
        }
        in_order(&mut laid.fragments);
        let boxed =
            Boxed { look, border: look.border, ends: Sides::all(true), link, quoted: false, inside: laid.fragments };
        Laid { fragments: vec![Fragment::new([0.0; 2], laid.size, Shown::Box(boxed))], ..laid }
    }
}

/// Puts `fragments` in the order they are drawn: what is placed over what isn't, by its layer, or
/// under all of it in a layer below none.
pub(crate) fn in_order(fragments: &mut [Fragment<'_>]) {
    if fragments.iter().any(|fragment| fragment.layer.is_some()) {
        fragments.sort_by_key(|fragment| {
            fragment.layer.map_or(0, |layer| if layer < 0 { i32::from(layer) } else { i32::from(layer) + 1 })
        });
    }
}

/// Whether a box of `margin` takes up what is left beside it.
pub(crate) fn takes_rest(margin: &Sides<Margin>) -> bool {
    margin.left.is_auto() || margin.right.is_auto()
}
