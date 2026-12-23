//! What every part of a layout works with: the page's manner, what it inherits from the boxes
//! around it, the room it has, and what it comes to.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use ore_core::document::{Alignment, Block, Direction, Look, Overflow, Side, Space, Text};

use crate::floats::{Beside, Floats};
use crate::placed::Placed;
use crate::text::Pieces;
use crate::wide::Wide;
use crate::{Fragment, Lines, Manner, Measure, Shown};

/// How much two lengths may differ and still fit one another: what sums of fractions are off by.
pub(crate) const NEAR: f32 = 0.02;

/// How many boxes one layout may lay out again once it knows how tall they are. A page nests that
/// need in a few boxes at most; one that nests it in every box would double the work with each.
const MOST_AGAIN: u32 = 4096;

/// One layout of a page.
pub(crate) struct Engine<'d, 'm> {
    pub measure: &'m dyn Measure,
    pub manner: Manner,
    /// Whether the widths a page sets, its pictures and its unbroken lines give way to the room
    /// they have.
    pub gives: bool,
    /// How wide each box asks to be, by its look.
    pub(crate) asked: RefCell<HashMap<*const Look, Wide>>,
    /// Each text in pieces, measured.
    pub(crate) pieces: RefCell<HashMap<*const Text, Rc<Pieces<'d>>>>,
    again: Cell<u32>,
}

/// What a box takes from those around it until it says otherwise.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Setting {
    pub alignment: Alignment,
    pub direction: Direction,
    /// How many lists it is in.
    pub lists: u8,
    /// The room its first line leaves at its start for the marker of the item it is in.
    pub lead: f32,
}

impl Setting {
    /// Inside a box of `look`.
    pub fn within(self, look: &Look) -> Self {
        Self {
            alignment: look.alignment.unwrap_or(self.alignment),
            direction: look.direction.unwrap_or(self.direction),
            ..self
        }
    }

    pub fn is_right_to_left(self) -> bool {
        self.direction == Direction::RightToLeft
    }

    /// The side its lines run up to: left, center, right or both.
    pub fn side(self) -> Side {
        match self.alignment.side {
            Side::Start if self.is_right_to_left() => Side::Right,
            Side::Start => Side::Left,
            side => side,
        }
    }
}

/// The room inside a box, for what is in it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Room {
    pub width: f32,
    /// How tall it is, where that is known before what is in it is laid out.
    pub height: Option<f32>,
}

/// A part of a page laid out: everything in it at its place from the part's left and top.
#[derive(Clone, Debug, Default)]
pub(crate) struct Laid<'d> {
    pub size: [f32; 2],
    pub fragments: Vec<Fragment<'d>>,
    /// How far down the baselines of its first and its last line are.
    pub first: Option<f32>,
    pub last: Option<f32>,
    /// The boxes in it that are placed by one around it.
    pub placed: Vec<Placed<'d>>,
}

impl<'d> Laid<'d> {
    /// One thing alone.
    pub fn one(fragment: Fragment<'d>) -> Self {
        Self { size: fragment.size, fragments: vec![fragment], ..Self::default() }
    }

    /// Adds `other`, `at` this far in and down.
    pub fn add(&mut self, other: Self, at: [f32; 2]) {
        self.first = self.first.or(other.first.map(|first| first + at[1]));
        self.last = other.last.map(|last| last + at[1]).or(self.last);
        self.add_aside(other, at);
    }

    /// Adds `other` out of the flow, whose lines are none of this one's.
    pub fn add_aside(&mut self, mut other: Self, at: [f32; 2]) {
        other.shift(at);
        self.fragments.append(&mut other.fragments);
        self.placed.append(&mut other.placed);
    }

    /// Sets the first text in it apart from the text before it, where it has any.
    pub fn set_apart(&mut self) -> bool {
        let first = first_text(&mut self.fragments);
        first.map(|lines| lines.apart = true).is_some()
    }

    /// Moves everything in it, but not what it is itself.
    pub fn shift(&mut self, by: [f32; 2]) {
        let places = self.fragments.iter_mut().map(|fragment| &mut fragment.at);
        for at in places.chain(self.placed.iter_mut().map(|placed| &mut placed.at)) {
            *at = [at[0] + by[0], at[1] + by[1]];
        }
    }
}

fn first_text<'f, 'd>(fragments: &'f mut [Fragment<'d>]) -> Option<&'f mut Lines<'d>> {
    fragments.iter_mut().find_map(|fragment| match &mut fragment.shown {
        Shown::Text(lines) => Some(lines),
        Shown::Box(boxed) => first_text(&mut boxed.inside),
        _ => None,
    })
}

impl<'d, 'm> Engine<'d, 'm> {
    pub fn new(measure: &'m dyn Measure, manner: Manner, gives: bool) -> Self {
        Self {
            measure,
            manner,
            gives,
            asked: RefCell::default(),
            pieces: RefCell::default(),
            again: Cell::new(MOST_AGAIN),
        }
    }

    /// Whether a box may be laid out once more, now that more is known of it.
    pub fn may_go_again(&self) -> bool {
        let left = self.again.get();
        self.again.set(left.saturating_sub(1));
        left > 0
    }

    /// How tall the room `space` leaves is.
    pub fn space(&self, space: Space) -> f32 {
        match &self.manner {
            Manner::Designed => space.as_designed(),
            Manner::Read(reading) => space.as_read(reading.paragraph),
        }
    }

    /// A length the page sets of its text, as large as the person reads.
    pub fn read(&self, length: f32) -> f32 {
        match &self.manner {
            Manner::Designed => length,
            Manner::Read(reading) => length * reading.scale,
        }
    }

    /// How wide the reader's line beside a quote is, and how far in from its edge what it quotes
    /// stands.
    pub fn quoting(&self) -> (f32, f32) {
        match &self.manner {
            Manner::Designed => (0.0, 0.0),
            Manner::Read(reading) => (reading.quote_line, reading.quote_line + reading.quote_indent),
        }
    }

    /// `blocks` in a box that keeps in the boxes set to a side in it: as tall as they reach.
    pub fn inside(&self, blocks: &'d [Block], room: Room, setting: Setting) -> Laid<'d> {
        let mut floats = Floats::default();
        let mut laid = self.flow(blocks.iter(), room, setting, &mut floats.beside());
        laid.size[1] = laid.size[1].max(floats.bottom());
        laid
    }

    /// `blocks` in a box of `look`: beside the boxes set to a side around it, unless it stands apart
    /// from them.
    pub fn within(
        &self,
        look: &Look,
        blocks: &'d [Block],
        room: Room,
        setting: Setting,
        beside: Option<Beside<'_>>,
    ) -> Laid<'d> {
        match beside {
            Some(mut beside) if look.overflow == Overflow::Shows => {
                self.flow(blocks.iter(), room, setting, &mut beside)
            }
            _ => self.inside(blocks, room, setting),
        }
    }
}
