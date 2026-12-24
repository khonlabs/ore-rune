//! Blocks one under another as a page's box is read, and the room between them: the margins of
//! blocks meet as CSS margins do, through the edge of a box that doesn't close them in too.

use ore_core::document::{Block, Look, Space};

/// The blocks of a box still open.
#[derive(Debug, Default)]
pub(super) struct Stack {
    blocks: Vec<Block>,
    /// The room above the first block that stands in the page's flow.
    lead: Space,
    /// The room waiting to go before the next one.
    room: Space,
    /// Whether any block stands in the flow yet.
    stands: bool,
    /// The place of the last room among the blocks, while nothing but boxes out of the flow follows
    /// it: the next block's margin meets it still.
    open_room: Option<usize>,
}

/// What a [`Stack`] comes to once its box closes.
#[derive(Debug, Default)]
pub(super) struct Stacked {
    pub blocks: Vec<Block>,
    /// The room above the first block and below the last, where the box lets it out.
    pub lead: Space,
    pub trail: Space,
}

impl Stack {
    /// The blocks of a box closed before, to be read on.
    pub fn reopened(stacked: Stacked) -> Self {
        let Stacked { blocks, lead, trail } = stacked;
        Self { stands: !blocks.is_empty(), blocks, lead, room: trail, open_room: None }
    }

    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }

    /// Room before the next block, which meets what is there.
    pub fn add_room(&mut self, room: Space) {
        if room.is_none() {
            return;
        }
        if !self.stands {
            self.lead = self.lead.meet(room);
        } else if let Some(Block::Space(open)) = self.open_room.and_then(|at| self.blocks.get_mut(at)) {
            *open = open.meet(room);
        } else {
            self.room = self.room.meet(room);
        }
    }

    pub fn push(&mut self, block: Block) {
        if let Block::Space(room) = block {
            return self.add_room(room);
        }
        let room = std::mem::take(&mut self.room);
        if !room.is_none() {
            self.open_room = Some(self.blocks.len());
            self.blocks.push(Block::Space(room));
        }
        if block.look().is_none_or(Look::flows) {
            (self.stands, self.open_room) = (true, None);
        }
        self.blocks.push(block);
    }

    /// The blocks of a box that draws nothing, in its place.
    pub fn splice(&mut self, stacked: Stacked) {
        self.add_room(stacked.lead);
        stacked.blocks.into_iter().for_each(|block| self.push(block));
        self.add_room(stacked.trail);
    }

    /// The blocks, once their box closes, the room at either end inside it where the box
    /// `closes` that end (top, bottom).
    pub fn finish(mut self, closes: (bool, bool)) -> Stacked {
        // With nothing standing between them, the margins of its two ends are one.
        let (lead, trail) = match (self.stands, closes.0) {
            (true, _) => (self.lead, self.room),
            (false, false) => (self.lead, Space::default()),
            (false, true) => (Space::default(), self.lead),
        };
        let mut stacked = Stacked { blocks: Vec::new(), lead, trail };
        if closes.0 && !lead.is_none() {
            self.blocks.insert(0, Block::Space(lead));
            stacked.lead = Space::default();
        }
        if closes.1 && !trail.is_none() {
            self.blocks.push(Block::Space(trail));
            stacked.trail = Space::default();
        }
        // Kept as long as its message is: with no room for blocks that never come.
        self.blocks.shrink_to_fit();
        stacked.blocks = self.blocks;
        stacked
    }
}

#[cfg(test)]
mod tests;
