//! The boxes set to a side, and the room they leave between them to the lines and boxes that flow
//! round them (CSS `float`).

use ore_core::document::{Clear, Float};

use crate::engine::NEAR;

/// The boxes set to a side in a box that keeps them in, by where they stand in it.
#[derive(Debug, Default)]
pub(crate) struct Floats {
    standing: Vec<Floated>,
}

#[derive(Clone, Copy, Debug)]
struct Floated {
    side: Float,
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
}

/// The boxes set to a side, as a block somewhere in the box that keeps them in sees them: every
/// place here is from that block's own left and top.
#[derive(Debug)]
pub(crate) struct Beside<'f> {
    floats: &'f mut Floats,
    at: [f32; 2],
}

impl Floats {
    /// As the box that keeps them in sees them.
    pub fn beside(&mut self) -> Beside<'_> {
        Beside { floats: self, at: [0.0; 2] }
    }

    /// How far down the lowest of them reaches.
    pub fn bottom(&self) -> f32 {
        self.standing.iter().map(|float| float.bottom).fold(0.0, f32::max)
    }
}

impl Beside<'_> {
    /// As a block `by` this far in and down this one sees them.
    pub fn moved(&mut self, by: [f32; 2]) -> Beside<'_> {
        Beside { floats: self.floats, at: [self.at[0] + by[0], self.at[1] + by[1]] }
    }

    /// From where to where they leave room, in a block `width` wide, from `down` for `tall` below
    /// it: the end may be before the start.
    pub fn open(&self, down: f32, tall: f32, width: f32) -> [f32; 2] {
        let top = self.at[1] + down;
        let bottom = top + tall.max(2.0 * NEAR);
        let mut open = [0.0, width];
        for float in self.floats.standing.iter().filter(|float| float.top < bottom - NEAR && float.bottom > top + NEAR)
        {
            match float.side {
                Float::Left => open[0] = open[0].max(float.right - self.at[0]),
                Float::Right => open[1] = open[1].min(float.left - self.at[0]),
            }
        }
        open
    }

    /// Where the first of them that stands beside `down` ends, below it.
    pub fn next(&self, down: f32) -> Option<f32> {
        self.next_of(self.count(), down)
    }

    /// As [`next`](Self::next), of the first `count` of them.
    pub fn next_of(&self, count: usize, down: f32) -> Option<f32> {
        let top = self.at[1] + down;
        let standing = self.floats.standing.iter().take(count);
        let ends = standing.map(|float| float.bottom).filter(|bottom| *bottom > top + NEAR);
        ends.reduce(f32::min).map(|bottom| bottom - self.at[1])
    }

    /// How far down what is asked to `clear` them starts, from `down`.
    pub fn below(&self, clear: Clear, down: f32) -> f32 {
        let clears = |side: Float| match clear {
            Clear::Nothing => false,
            Clear::Left => side == Float::Left,
            Clear::Right => side == Float::Right,
            Clear::Both => true,
        };
        let ends = self.floats.standing.iter().filter(|float| clears(float.side)).map(|float| float.bottom);
        ends.map(|bottom| bottom - self.at[1]).fold(down, f32::max)
    }

    /// Sets a box of `size` to `side` of a block `width` wide: as high as it fits, no higher than
    /// `down` nor than one set before it.
    pub fn place(&mut self, side: Float, size: [f32; 2], down: f32, width: f32) -> [f32; 2] {
        let above = self.floats.standing.iter().map(|float| float.top - self.at[1]);
        let mut top = above.fold(down, f32::max);
        let left = loop {
            let [from, to] = self.open(top, size[1], width);
            let next = if size[0] <= to - from + NEAR { None } else { self.next(top) };
            match (next, side) {
                (Some(next), _) => top = next,
                (None, Float::Left) => break from,
                (None, Float::Right) => break to - size[0],
            }
        };
        let [x, y] = [self.at[0] + left, self.at[1] + top];
        self.floats.standing.push(Floated { side, left: x, right: x + size[0], top: y, bottom: y + size[1] });
        [left, top]
    }

    /// How many are set, to go [`back_to`](Self::back_to).
    pub fn count(&self) -> usize {
        self.floats.standing.len()
    }

    /// Takes back every one but the first `count`.
    pub fn back_to(&mut self, count: usize) {
        self.floats.standing.truncate(count);
    }
}
