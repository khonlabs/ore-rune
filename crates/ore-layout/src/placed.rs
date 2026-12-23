//! Boxes placed by coordinates in the box around them that is placed itself, or in the page (CSS
//! `position: absolute`).

use crate::boxes::{Edges, Size, Want};
use crate::engine::{Engine, Laid, Room, Setting};
use crate::thing::Thing;

/// A box that waits for the one that places it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Placed<'d> {
    pub thing: Thing<'d>,
    /// Where it would stand if it weren't placed: where it does on a side it says nothing of.
    pub at: [f32; 2],
    pub setting: Setting,
}

impl<'d> Engine<'d, '_> {
    /// Lays out the boxes `content` leaves to be placed, in the box around it with `edges` and `size`
    /// that places them. They and `content` are from where the box's content starts.
    pub fn settle(&self, content: &mut Laid<'d>, edges: &Edges, size: [f32; 2]) {
        let border = &edges.border;
        // A box placed inside its frame, over its padding.
        let place =
            [size[0] - border.left - border.right, size[1] - border.top - border.bottom].map(|side| side.max(0.0));
        let start = [-edges.padding.left, -edges.padding.top];
        // One of them may leave others of its own to be placed.
        while let Some(placed) = (!content.placed.is_empty()).then(|| content.placed.remove(0)) {
            let (mut laid, at) = self.place(&placed, place, [placed.at[0] - start[0], placed.at[1] - start[1]]);
            laid.first = None;
            laid.last = None;
            content.add_aside(laid, [start[0] + at[0], start[1] + at[1]]);
        }
    }

    /// `placed` in a box `size` large, where it would stand `at` in it unplaced.
    fn place(&self, placed: &Placed<'d>, size: [f32; 2], at: [f32; 2]) -> (Laid<'d>, [f32; 2]) {
        let Placed { thing, setting, .. } = *placed;
        let look = thing.look();
        let inset = look.position.unwrap_or_default().inset;
        let room = Room { width: size[0], height: Some(size[1]) };
        let across = [inset.left, inset.right].map(|side| side.map(|side| side.of(size[0])));
        let down = [inset.top, inset.bottom].map(|side| side.map(|side| side.of(size[1])));
        let margin = look.margin.map(|margin| margin.of(size[0]));
        let around = [margin.left + margin.right, margin.top + margin.bottom];

        // Between both of its sides it is as large as they leave it; else as large as what it holds.
        let between = |sides: [Option<f32>; 2], whole: f32, around: f32| match sides {
            [Some(start), Some(end)] => Some((whole - start - end - around).max(0.0)),
            _ => None,
        };
        let free = match across {
            [Some(side), None] | [None, Some(side)] => size[0] - side - around[0],
            [None, None] => size[0] - at[0] - around[0],
            _ => between(across, size[0], around[0]).unwrap_or(size[0]),
        };
        let want = if across.iter().all(Option::is_some) { Want::Fill } else { Want::Fit };
        let width = self.width(thing, room, free, want);
        let height =
            between(down, size[1], around[1]).filter(|_| look.height.is_none() && !matches!(thing, Thing::Image(_)));
        let laid = self.lay(thing, Size { width, height }, room, setting, None);

        let stands =
            |sides: [Option<f32>; 2], auto: [bool; 2], whole: f32, own: f32, margin: [f32; 2], unplaced: f32| {
                match sides {
                    [Some(start), Some(end)] => {
                        let left = whole - start - end - own;
                        match auto {
                            [true, true] => start + (left / 2.0).max(0.0),
                            [true, false] => whole - end - margin[1] - own,
                            _ => start + margin[0],
                        }
                    }
                    [Some(start), None] => start + margin[0],
                    [None, Some(end)] => whole - end - margin[1] - own,
                    [None, None] => unplaced + margin[0],
                }
            };
        let auto = look.margin.map(|margin| margin.is_auto());
        let left = stands(across, [auto.left, auto.right], size[0], laid.size[0], [margin.left, margin.right], at[0]);
        let top = stands(down, [auto.top, auto.bottom], size[1], laid.size[1], [margin.top, margin.bottom], at[1]);
        (laid, [left, top])
    }
}
