//! How wide a box asks to be, before it is known how wide it may: what a table shares its room by,
//! and how wide a box is that is as wide as what is in it (CSS `min-content` and `max-content`).

use ore_core::document::{Axis, Block, Extent, Float, Frame, Length, Look};

use crate::boxes::{Edges, outer};
use crate::engine::Engine;
use crate::thing::Thing;

/// How wide a box asks to be.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Wide {
    /// The narrowest it is with nothing in it running out: as wide as the longest word or picture.
    pub least: f32,
    /// With each of its lines as long as it gets.
    pub most: f32,
}

impl Wide {
    pub fn plus(self, more: f32) -> Self {
        Self { least: (self.least + more).max(0.0), most: (self.most + more).max(0.0) }
    }

    /// Of two one under another.
    pub fn over(self, other: Self) -> Self {
        Self { least: self.least.max(other.least), most: self.most.max(other.most) }
    }

    /// How wide a box is that is as wide as what is in it, in a room `free` wide.
    pub fn within(self, free: f32) -> f32 {
        self.most.min(free).max(self.least)
    }
}

/// `length` where it is no share of a room that isn't known yet.
pub(crate) fn known(length: Option<Length>) -> Option<f32> {
    length.and_then(Length::fixed)
}

impl<'d> Engine<'d, '_> {
    /// How wide `thing` asks to be, from the outer edges of its frame.
    pub fn asks(&self, thing: Thing<'d>) -> Wide {
        let look = thing.look();
        if let Thing::Image(image) = thing {
            return self.picture_asks(image);
        }
        let edges = Edges::of(look, 0.0).across();
        let across = |length: Option<Length>| known(length).map(|length| outer(length, look.sizing, edges));
        let mut wide = match look.width {
            Some(Extent::Length(length)) if !length.is_share() => {
                let width = outer(length.of(0.0), look.sizing, edges);
                // What gives way asks for it, and does with less.
                let least = if self.gives { width.min(self.asks_inside(thing).least) } else { width };
                Wide { least, most: width }
            }
            Some(Extent::Least) => {
                let least = self.asks_inside(thing).least;
                Wide { least, most: least }
            }
            Some(Extent::Most) if !self.gives => {
                let most = self.asks_inside(thing).most;
                Wide { least: most, most }
            }
            _ => self.asks_inside(thing),
        };
        if let Some(most) = across(look.max_width) {
            wide = Wide { least: wide.least.min(most), most: wide.most.min(most) };
        }
        if let Some(least) = across(look.min_width) {
            let held = if self.gives { wide.least } else { wide.least.max(least) };
            wide = Wide { least: held, most: wide.most.max(least) };
        }
        if matches!(thing, Thing::Table(_)) {
            let held = self.asks_inside(thing).least;
            wide = Wide { least: wide.least.max(held), most: wide.most.max(held) };
        }
        wide
    }

    /// As [`asks`](Self::asks), with the margins beside it.
    pub fn asks_around(&self, thing: Thing<'d>) -> Wide {
        let margin = thing.look().margin;
        self.asks(thing).plus(margin.left.of(0.0) + margin.right.of(0.0))
    }

    /// How wide what is in `thing` makes it, whatever width it is given.
    pub fn asks_inside(&self, thing: Thing<'d>) -> Wide {
        let key: *const Look = thing.written();
        if let Some(asked) = self.asked.borrow().get(&key) {
            return *asked;
        }
        let edges = Edges::of(thing.look(), 0.0).across();
        let wide = match thing {
            Thing::Frame(frame) => self.asks_blocks(&frame.blocks).plus(edges),
            Thing::Quote(frame) => self.asks_blocks(&frame.blocks).plus(self.quoting().1),
            Thing::List(list) => {
                let items = list.items.iter().map(|item| {
                    let look = &item.look;
                    self.asks_blocks(&item.blocks).plus(Edges::of(look, 0.0).across())
                });
                items.fold(Wide::default(), Wide::over).plus(self.markers_room(list, 0.0) + edges)
            }
            Thing::Table(table) => self.table_asks(table),
            Thing::Image(image) => self.picture_asks(image),
            Thing::Flex(flex) => {
                let items = flex.items.iter().filter(|item| !item.look.is_placed()).map(|item| self.item_asks(item));
                let count = flex.items.iter().filter(|item| !item.look.is_placed()).count();
                let gaps = flex.gap.across.get() * count.saturating_sub(1) as f32;
                match flex.axis {
                    Axis::Across => {
                        let sum = items.fold(Wide::default(), |sum, item| Wide {
                            least: if flex.wrap { sum.least.max(item.least) } else { sum.least + item.least },
                            most: sum.most + item.most,
                        });
                        Wide { least: sum.least + if flex.wrap { 0.0 } else { gaps }, most: sum.most + gaps }
                    }
                    Axis::Down => items.fold(Wide::default(), Wide::over),
                }
                .plus(edges)
            }
            Thing::Grid(grid) => self.grid_asks(grid).plus(edges),
        };
        self.asked.borrow_mut().insert(key, wide);
        wide
    }

    /// How wide one of a flexible row's boxes asks to be, its margins included.
    fn item_asks(&self, item: &'d Frame) -> Wide {
        let wide = self.asks_around(Thing::Frame(item));
        // One that starts from a length of its own and doesn't change is as wide as that.
        let Some(basis) = known(item.look.share.basis).filter(|basis| *basis > 0.0) else { return wide };
        let edges = Edges::of(&item.look, 0.0).across();
        let margin = item.look.margin.left.of(0.0) + item.look.margin.right.of(0.0);
        let basis = outer(basis, item.look.sizing, edges) + margin;
        let shrinks = item.look.share.shrink > 0;
        Wide { least: if shrinks { wide.least } else { wide.least.max(basis) }, most: wide.most.max(basis) }
    }

    /// How wide `blocks`, one under another, ask to be.
    pub fn asks_blocks(&self, blocks: &'d [Block]) -> Wide {
        let mut wide = Wide::default();
        // How wide the boxes set to a side are, that stand beside what comes next.
        let mut beside = 0.0;
        for block in blocks {
            match block {
                Block::Space(_) | Block::Rule => {}
                Block::Paragraph(_) | Block::Heading(_) | Block::Preformatted(_) => {
                    let text = self.text_asks(block);
                    wide = wide.over(Wide { most: text.most + beside, ..text });
                }
                _ => {
                    let Some(thing) = Thing::of(block, &self.manner) else { continue };
                    let look = thing.look();
                    if look.is_placed() {
                        continue;
                    }
                    let asked = self.asks_around(thing);
                    if look.clear != ore_core::document::Clear::Nothing {
                        beside = 0.0;
                    }
                    if let Some(Float::Left | Float::Right) = look.float {
                        beside += asked.most;
                        wide = wide.over(Wide { least: asked.least, most: beside });
                    } else {
                        wide = wide.over(Wide { most: asked.most + beside, ..asked });
                    }
                }
            }
        }
        wide
    }
}
