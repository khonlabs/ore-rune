//! Blocks one under another, and the boxes set to a side among them.

use ore_core::document::{Block, Float, Look, READING, Side};

use crate::boxes::{Size, Want};
use crate::engine::{Engine, Laid, NEAR, Room, Setting};
use crate::floats::Beside;
use crate::placed::Placed;
use crate::thing::Thing;
use crate::{Fragment, Manner, Shown};

/// How tall a browser draws a line across the page, and the reader.
const RULE: f32 = 2.0;
const HAIRLINE: f32 = 1.0;

/// How much room between two texts reads as a blank line: half of one.
const APART: f32 = READING / 2.0;

impl<'d> Engine<'d, '_> {
    /// `blocks` one under another in `room`, round the boxes set to a side `beside` them.
    pub fn flow(
        &self,
        blocks: impl Iterator<Item = &'d Block>,
        room: Room,
        setting: Setting,
        beside: &mut Beside<'_>,
    ) -> Laid<'d> {
        let mut flow = Laid::default();
        let mut setting = setting;
        let mut down = 0.0;
        let mut apart = false;
        for block in blocks {
            let (mut laid, at) = match block {
                Block::Space(space) => {
                    let height = self.space(*space);
                    down += height;
                    apart |= height >= APART;
                    continue;
                }
                Block::Rule => self.rule(room, setting, beside, down),
                Block::Paragraph(_) | Block::Heading(_) | Block::Preformatted(_) => {
                    (self.text(block, room, setting, &mut beside.moved([0.0, down])), [0.0, down])
                }
                Block::Quote(_)
                | Block::List(_)
                | Block::Table(_)
                | Block::Image(_)
                | Block::Frame(_)
                | Block::Flex(_)
                | Block::Grid(_) => {
                    let Some(thing) = Thing::of(block, &self.manner) else { continue };
                    let look = thing.look();
                    if look.is_placed() {
                        flow.placed.push(Placed { thing, at: [0.0, down], setting });
                        continue;
                    }
                    if let Some(side) = look.float {
                        let from = beside.below(look.clear, down);
                        let (laid, at) = self.float(thing, side, room, setting, beside, from);
                        flow.add_aside(laid, at);
                        continue;
                    }
                    down = beside.below(look.clear, down);
                    self.block(thing, room, setting, beside, down)
                }
            };
            down = at[1] + laid.size[1];
            apart = apart && !laid.set_apart();
            flow.add(laid, at);
            setting.lead = 0.0;
        }
        flow.size = [room.width, down];
        flow
    }

    /// `thing` on lines of its own, `down` this far, and where it stands.
    fn block(
        &self,
        thing: Thing<'d>,
        room: Room,
        setting: Setting,
        beside: &mut Beside<'_>,
        down: f32,
    ) -> (Laid<'d>, [f32; 2]) {
        let look = thing.look();
        let [left, right] = [look.margin.left.of(room.width), look.margin.right.of(room.width)];
        let own = [left, room.width - right];
        if !thing.is_apart() {
            let width = self.width(thing, room, own[1] - own[0], Want::Fill);
            let at = [across(look, width, own, setting), down];
            let size = Size { width, height: None };
            return (self.lay(thing, size, room, setting, Some(beside.moved(at))), at);
        }
        let mut down = down;
        loop {
            // Beside those set to a side where there is room for it, or else below them.
            let next = beside.next(down);
            let free = |beside: &Beside<'_>, tall: f32| {
                let [from, to] = beside.open(down, tall, room.width);
                [from.max(own[0]), to.min(own[1])]
            };
            let open = free(beside, 0.0);
            let width = self.width(thing, room, open[1] - open[0], Want::Fill);
            let fits = |[from, to]: [f32; 2]| width <= to - from + NEAR;
            if next.is_none() || fits(open) {
                let laid = self.lay(thing, Size { width, height: None }, room, setting, None);
                let open = free(beside, laid.size[1]);
                if next.is_none() || fits(open) {
                    return (laid, [across(look, width, open, setting), down]);
                }
            }
            down = next.unwrap_or(down);
        }
    }

    /// `thing` set to `side`, no higher than `down`, and where it stands.
    pub fn float(
        &self,
        thing: Thing<'d>,
        side: Float,
        room: Room,
        setting: Setting,
        beside: &mut Beside<'_>,
        down: f32,
    ) -> (Laid<'d>, [f32; 2]) {
        let margin = thing.look().margin.map(|margin| margin.of(room.width));
        let width = self.width(thing, room, room.width - margin.left - margin.right, Want::Fit);
        let laid = self.lay(thing, Size { width, height: None }, room, setting, None);
        let outer = [width + margin.left + margin.right, laid.size[1] + margin.top + margin.bottom];
        let [left, top] = beside.place(side, outer, down, room.width);
        (laid, [left + margin.left, top + margin.top])
    }

    /// A line across the page.
    fn rule(&self, room: Room, setting: Setting, beside: &Beside<'_>, down: f32) -> (Laid<'d>, [f32; 2]) {
        let tall = if matches!(self.manner, Manner::Designed) { RULE } else { HAIRLINE };
        let [from, to] = beside.open(down, tall, room.width);
        let width = (to - from).max(0.0);
        let at = [across(&Look::default(), width, [from, to], setting), down];
        (Laid::one(Fragment::new([0.0; 2], [width, tall], Shown::Rule)), at)
    }
}

/// How far in a box of `look`, `width` wide, starts between `from` and `to`: where its margins put
/// it, or else its page's alignment of boxes.
fn across(look: &Look, width: f32, [from, to]: [f32; 2], setting: Setting) -> f32 {
    let left = to - from - width;
    let start = if setting.is_right_to_left() { to - width } else { from };
    match (look.margin.left.is_auto(), look.margin.right.is_auto()) {
        _ if left <= 0.0 => start,
        (true, true) => from + left / 2.0,
        (true, false) => to - width,
        (false, true) => from,
        (false, false) if setting.alignment.boxes => match setting.side() {
            Side::Center => from + left / 2.0,
            Side::Right => to - width,
            Side::Left | Side::Start | Side::Both => from,
        },
        (false, false) => start,
    }
}
