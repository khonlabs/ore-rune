//! The boxes open in a page: what each holds so far, and what it becomes in the document when it
//! closes.

use ore_core::document::{
    Alignment, Anchor, Atom, Block, Direction, Flex, Frame, Grid, Item, List, Look, Position, Space, Table,
};

use super::super::MAX_NESTING;
use super::super::css::Areas;
use super::super::flow::Flow;
use super::Builder;
use super::look::is_flat;
use super::stack::{Stack, Stacked};
use super::tables::TableParts;

/// A box open, or the page itself.
#[derive(Debug)]
pub(super) struct Entry {
    pub container: Container,
    /// The lines being written right inside it.
    pub flow: Flow,
    pub stack: Stack,
    /// How what is in it is set across it, until a box inside says otherwise.
    pub alignment: Alignment,
    pub direction: Direction,
    /// How many elements were open when it opened.
    pub depth: usize,
    /// No tag of the page's opened it: it holds what stands loose where only cells, rows or items
    /// do, up to the first of those.
    pub is_anonymous: bool,
    /// A box inside is placed by it.
    pub anchors: bool,
}

/// What an open box is.
#[derive(Debug)]
pub(super) enum Container {
    Page,
    Frame(Role, Frame),
    Quote(Frame),
    List(List),
    /// One of the list right around it.
    Item(Item),
    Table(Box<TableParts>),
    Cell(ore_core::document::Cell),
    Caption,
    Flex(Flex),
    Grid(Grid, Option<Areas>),
}

/// How a frame stands to what is around it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Role {
    /// Under what is before it.
    Block,
    /// In a line of text.
    Atom,
    /// Out of the page's flow: set to a side, or placed.
    Aside,
    /// One of the flexible row or grid right around it.
    Item,
}

impl Container {
    pub fn look_mut(&mut self) -> Option<&mut Look> {
        match self {
            Self::Frame(_, frame) | Self::Quote(frame) => Some(&mut frame.look),
            Self::List(list) => Some(&mut list.look),
            Self::Item(item) => Some(&mut item.look),
            Self::Table(parts) => Some(&mut parts.table.look),
            Self::Cell(cell) => Some(&mut cell.look),
            Self::Flex(flex) => Some(&mut flex.look),
            Self::Grid(grid, _) => Some(&mut grid.look),
            Self::Page | Self::Caption => None,
        }
    }

    /// Whether blocks stand right in it, rather than its rows, its items or its boxes.
    fn holds_blocks(&self) -> bool {
        !matches!(self, Self::List(_) | Self::Table(_) | Self::Flex(_) | Self::Grid(..))
    }

    /// Whether it is one of the boxes that count towards how deep a page nests: not the cells,
    /// items and rows a counted one is made of.
    fn is_level(&self) -> bool {
        matches!(
            self,
            Self::Frame(Role::Block | Role::Atom | Role::Aside, _)
                | Self::Quote(_)
                | Self::List(_)
                | Self::Table(_)
                | Self::Flex(_)
                | Self::Grid(..)
        )
    }
}

impl Entry {
    pub fn page() -> Self {
        Self {
            container: Container::Page,
            flow: Flow::default(),
            stack: Stack::default(),
            alignment: Alignment::default(),
            direction: Direction::default(),
            depth: 0,
            is_anonymous: false,
            anchors: false,
        }
    }
}

impl Builder<'_> {
    /// The innermost box open.
    pub(super) fn here(&mut self) -> &mut Entry {
        self.containers.last_mut().unwrap_or(&mut self.page)
    }

    pub(super) fn container(&self) -> &Container {
        &self.containers.last().unwrap_or(&self.page).container
    }

    /// Whether one more box may open inside those open.
    pub(super) fn has_room(&self) -> bool {
        self.levels < MAX_NESTING
    }

    /// Opens `container` right here, its lines and boxes set as `alignment` and `direction` say:
    /// what is written here first is under it.
    pub(super) fn open_container(&mut self, container: Container, alignment: Alignment, direction: Direction) {
        self.levels += usize::from(container.is_level());
        let mut flow = Flow::default();
        let computed = self.computed();
        flow.within_link(computed.link.as_deref());
        flow.keep_unbroken(!computed.white_space.wraps());
        self.containers.push(Entry {
            container,
            flow,
            stack: Stack::default(),
            alignment,
            direction,
            depth: self.open.len(),
            is_anonymous: false,
            anchors: false,
        });
    }

    /// Opens `container` for what stands loose here.
    pub(super) fn open_anonymous(&mut self, mut container: Container) {
        if !matches!(container, Container::Item(_))
            && let Some(look) = container.look_mut()
        {
            self.align(look);
        }
        self.open_own(container);
        self.here().is_anonymous = true;
    }

    /// Ends the paragraph being written, adding it to the box it is in.
    pub(super) fn flush(&mut self) {
        let here = self.here();
        if let Some(block) = here.flow.take() {
            here.stack.push(block);
        }
    }

    /// Adds `block` under what is written here.
    pub(super) fn add(&mut self, block: Block) {
        self.flush();
        self.here().stack.push(block);
    }

    pub(super) fn add_room(&mut self, room: Space) {
        if !room.is_none() {
            self.flush();
            self.here().stack.add_room(room);
        }
    }

    /// Sets `atom` in the line being written.
    pub(super) fn add_atom(&mut self, atom: Atom) {
        self.settle_line();
        self.here().flow.atom(atom);
    }

    /// Adds a box out of the page's flow: in the line being written, or before the next.
    pub(super) fn add_aside(&mut self, atom: Atom) {
        if self.here().flow.is_line_open() {
            return self.here().flow.atom(atom);
        }
        self.add(match atom {
            Atom::Image(image) => Block::Image(image),
            Atom::Frame(frame) => unwrapped(frame),
        });
    }

    /// Closes the innermost box, adding what it comes to to the one around it.
    pub(super) fn close_container(&mut self) {
        self.flush();
        let Some(mut entry) = self.containers.pop() else { return };
        self.levels -= usize::from(entry.container.is_level());
        // A box moved from where it would stand by nothing is only what others are placed by.
        let anchors = entry.anchors;
        if let Some(look) = entry.container.look_mut()
            && !anchors
            && look.position == Some(Position { from: Anchor::Itself, ..Position::default() })
        {
            look.position = None;
        }
        let stack = entry.stack;
        debug_assert!(entry.container.holds_blocks() || stack.is_empty(), "blocks stand in no part of it");
        match entry.container {
            Container::Page => {}
            Container::Frame(role, frame) => self.close_frame(role, frame, stack),
            Container::Quote(mut frame) => {
                let stacked = stack.finish((frame.look.closes_top(), frame.look.closes_bottom()));
                let (lead, trail) = (stacked.lead, stacked.trail);
                frame.blocks = stacked.blocks;
                self.add_room(lead);
                if !frame.blocks.is_empty() || !is_flat(&frame.look) {
                    self.add(Block::Quote(frame));
                }
                self.add_room(trail);
            }
            Container::List(list) => self.close_list(list),
            Container::Item(mut item) => {
                let stacked = stack.finish((item.look.closes_top(), item.look.closes_bottom()));
                (item.above, item.below) = (item.above.meet(stacked.lead), item.below.meet(stacked.trail));
                item.blocks = stacked.blocks;
                if let Container::List(list) = &mut self.here().container {
                    list.items.push(item);
                }
            }
            Container::Table(parts) => self.close_table(*parts),
            Container::Cell(mut cell) => {
                cell.blocks = stack.finish((true, true)).blocks;
                if let Container::Table(parts) = &mut self.here().container {
                    parts.add_cell(cell);
                }
            }
            Container::Caption => {
                let blocks = stack.finish((true, true)).blocks;
                if let Container::Table(parts) = &mut self.here().container {
                    parts.table.caption.extend(blocks);
                }
            }
            Container::Flex(flex) => {
                if !flex.items.is_empty() || !is_flat(&flex.look) {
                    self.add(Block::Flex(flex));
                }
            }
            Container::Grid(grid, _) => {
                if !grid.items.is_empty() || !is_flat(&grid.look) {
                    self.add(Block::Grid(grid));
                }
            }
        }
    }

    fn close_frame(&mut self, role: Role, mut frame: Frame, stack: Stack) {
        if role == Role::Block {
            let stacked = stack.finish((frame.look.closes_top(), frame.look.closes_bottom()));
            // One that comes to draw nothing is what it holds.
            if frame.look == Look::default() {
                return self.splice(stacked);
            }
            self.add_room(stacked.lead);
            frame.blocks = stacked.blocks;
            if !frame.blocks.is_empty() || !is_flat(&frame.look) {
                self.add(Block::Frame(frame));
            }
            return self.add_room(stacked.trail);
        }
        frame.blocks = stack.finish((true, true)).blocks;
        let shows = !frame.blocks.is_empty() || frame.look.shows();
        match role {
            Role::Atom if shows => self.add_atom(Atom::Frame(frame)),
            Role::Aside if shows => self.add_aside(Atom::Frame(frame)),
            Role::Item => self.add_item(frame),
            _ => {}
        }
    }

    /// Adds one of the boxes of the flexible row or grid right around it.
    pub(super) fn add_item(&mut self, item: Frame) {
        match &mut self.here().container {
            Container::Flex(flex) => flex.items.push(item),
            Container::Grid(grid, _) => grid.items.push(item),
            _ => self.add(Block::Frame(item)),
        }
    }

    fn splice(&mut self, stacked: Stacked) {
        self.flush();
        self.here().stack.splice(stacked);
    }

    /// A list's own margins and its first and last items' meet, where nothing of it is between.
    fn close_list(&mut self, mut list: List) {
        let (mut lead, mut trail) = (Space::default(), Space::default());
        if !list.look.closes_top()
            && let Some(first) = list.items.first_mut()
        {
            lead = std::mem::take(&mut first.above);
        }
        if !list.look.closes_bottom()
            && let Some(last) = list.items.last_mut()
        {
            trail = std::mem::take(&mut last.below);
        }
        self.add_room(lead);
        if !list.items.is_empty() || !is_flat(&list.look) {
            self.add(Block::List(list));
        }
        self.add_room(trail);
    }

    fn close_table(&mut self, parts: TableParts) {
        let table = parts.finish();
        if !table.rows.is_empty() {
            return self.add(Block::Table(table));
        }
        // With no row in it, a table is its caption, and its own box where that takes room.
        self.splice(Stacked { blocks: table.caption, ..Stacked::default() });
        if !is_flat(&table.look) {
            self.add(Block::Frame(Frame { look: table.look, ..Frame::default() }));
        }
    }
}

/// `frame` as a block of its own: a table in a frame that only says where it stands is that table.
fn unwrapped(mut frame: Frame) -> Block {
    let outer = &frame.look;
    let stands = Look {
        margin: outer.margin,
        float: outer.float,
        clear: outer.clear,
        position: outer.position,
        ..Look::default()
    };
    if *outer == stands
        && frame.link.is_none()
        && let [Block::Table(_)] = frame.blocks.as_slice()
        && let Some(Block::Table(table)) = frame.blocks.pop()
    {
        let Look { margin, float, clear, position, .. } = frame.look;
        return Block::Table(Table { look: Look { margin, float, clear, position, ..table.look }, ..table });
    }
    Block::Frame(frame)
}
