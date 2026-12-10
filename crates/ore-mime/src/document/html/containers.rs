//! What gathers blocks while its element is open: a box, a flexible row, a table, a list or a
//! quote; and the room between blocks, which margins leave and which meets as CSS margins do.

use ore_core::document::{
    Alignment, Atom, Block, Border, Cell, Cross, Frame, Href, Justify, List, ListKind, Look, MAX_SPAN, Px, Row, Space,
    Table, VerticalAlign,
};

use super::super::css::Declared;
use super::super::tree::Tag;
use super::style::{self, GRAY};
use super::{Builder, Kind};

/// What a box is to what holds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FrameRole {
    /// On lines of its own.
    Block,
    /// Set in a line of text, as wide as its content.
    Atom,
    /// One of a flexible row's boxes.
    Item,
}

/// What blocks go into while an element that gathers them is open.
#[derive(Debug)]
pub(super) enum Container {
    /// A quote's blocks, or a caption's.
    Blocks(Vec<Block>),
    List {
        kind: ListKind,
        items: Vec<Vec<Block>>,
    },
    Table {
        table: Table,
        caption: Vec<Block>,
        cells: CellDefaults,
        /// Whether a row is open for the next cell to go in.
        row: RowState,
    },
    Frame {
        frame: Frame,
        role: FrameRole,
        /// Whether it joins the row of pictures and boxes before it, once closed.
        joins: bool,
    },
    Row {
        row: Row,
        /// What sits in the row outside any element of its own: one box of its own.
        loose: Option<Frame>,
    },
}

/// Where a table being read is among its rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RowState {
    /// Before its first row or after one has ended. The tree a page is read from has every cell
    /// in a row, the rows a page leaves out made, so no cell comes here.
    Between,
    /// In a row, whose `valign` puts its cells down it where it says.
    Open { vertical: Option<VerticalAlign> },
}

/// A container, the room waiting to go before the next block in it, and where content sits
/// across it.
#[derive(Debug)]
pub(super) struct Entry {
    pub container: Container,
    space: Space,
    alignment: Alignment,
}

/// What a table's attributes give each of its cells.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct CellDefaults {
    padding: Px,
    border: Option<Border>,
}

impl Container {
    /// Where the next block goes: the last item or cell, made when there is none yet.
    fn blocks(&mut self) -> &mut Vec<Block> {
        match self {
            Self::Blocks(blocks) => blocks,
            Self::List { items, .. } => {
                if items.is_empty() {
                    items.push(Vec::new());
                }
                let last = items.len() - 1;
                &mut items[last]
            }
            Self::Table { table, cells, .. } => {
                if table.rows.is_empty() {
                    table.rows.push(Vec::new());
                }
                let row = table.rows.len() - 1;
                let row = &mut table.rows[row];
                if row.is_empty() {
                    row.push(cells.cell(Look::default()));
                }
                let cell = row.len() - 1;
                &mut row[cell].blocks
            }
            Self::Frame { frame, .. } => &mut frame.blocks,
            Self::Row { loose, .. } => &mut loose.get_or_insert_with(Frame::default).blocks,
        }
    }
}

impl Entry {
    /// Where content sits across where the next block goes ([`Container::blocks`]): across a
    /// table's last cell, which keeps an alignment of its own where it has another than the
    /// table's, else across the container.
    fn alignment(&self) -> Alignment {
        match &self.container {
            Container::Table { table, .. } => table
                .rows
                .last()
                .and_then(|row| row.last())
                .and_then(|cell| cell.look.alignment)
                .unwrap_or(self.alignment),
            _ => self.alignment,
        }
    }
}

impl CellDefaults {
    /// A cell of `look`, given the table's padding and frame where its styles set none.
    fn cell(&self, mut look: Look) -> Cell {
        if look.padding == Default::default() {
            look.padding = ore_core::document::Sides::all(self.padding);
        }
        if let Some(border) = self.border
            && look.border == Default::default()
        {
            look.border = ore_core::document::Sides::all(border);
        }
        Cell { look, ..Cell::new(Vec::new()) }
    }
}

/// `blocks` without room at either end: the edges of a quote, a list item or the page.
pub(super) fn trim(blocks: &mut Vec<Block>) {
    while matches!(blocks.last(), Some(Block::Space(_))) {
        blocks.pop();
    }
    let leading = blocks.iter().take_while(|block| matches!(block, Block::Space(_))).count();
    blocks.drain(..leading);
}

impl Builder<'_> {
    pub(super) fn push_container(&mut self, container: Container, alignment: Alignment) {
        self.containers.push(Entry { container, space: Space::default(), alignment });
    }

    /// Where content sits across where the next block goes, in the innermost container.
    pub(super) fn alignment(&self) -> Alignment {
        self.containers.last().map_or_else(Alignment::default, Entry::alignment)
    }

    /// Whether what holds the next element is a flexible row, of which it is then a box.
    pub(super) fn in_flex_row(&self) -> bool {
        matches!(self.containers.last(), Some(Entry { container: Container::Row { .. }, .. }))
            && self.open.last().is_some_and(|open| open.kind == Kind::Flex)
    }

    pub(super) fn in_table(&self) -> bool {
        matches!(self.containers.last(), Some(Entry { container: Container::Table { .. }, .. }))
    }

    pub(super) fn in_list(&self) -> bool {
        matches!(self.containers.last(), Some(Entry { container: Container::List { .. }, .. }))
    }

    /// Whether a list is open anywhere around the next element, an item of it or deeper.
    pub(super) fn within_list(&self) -> bool {
        self.containers.iter().any(|entry| matches!(entry.container, Container::List { .. }))
    }

    /// Room before the next block, meeting any already waiting.
    pub(super) fn add_space(&mut self, space: Space) {
        if space.is_none() {
            return;
        }
        let waiting = match self.containers.last_mut() {
            Some(entry) => &mut entry.space,
            None => &mut self.root_space,
        };
        *waiting = waiting.meet(space);
    }

    /// Adds `block` where blocks go now, after the room waiting before it.
    pub(super) fn push_block(&mut self, block: Block) {
        let waiting = match self.containers.last_mut() {
            Some(entry) => std::mem::take(&mut entry.space),
            None => std::mem::take(&mut self.root_space),
        };
        let target = self.target();
        if !waiting.is_none() {
            target.push(Block::Space(waiting));
        }
        target.push(block);
    }

    pub(super) fn target(&mut self) -> &mut Vec<Block> {
        match self.containers.last_mut() {
            Some(entry) => entry.container.blocks(),
            None => &mut self.root,
        }
    }

    /// Takes the room waiting in the innermost container: what comes after its last block.
    fn take_space(&mut self) -> Space {
        self.containers.last_mut().map_or_else(Space::default, |entry| std::mem::take(&mut entry.space))
    }

    /// Opens a box of `look` around what comes next, in `role`.
    pub(super) fn open_frame(&mut self, mut look: Look, alignment: Alignment, role: FrameRole, link: Option<Href>) {
        if alignment != self.alignment() {
            look.alignment = Some(alignment);
        }
        // A box in a line joins the row of pictures and boxes before it on its line, those still
        // waiting to see whether words join them included.
        let joins =
            role == FrameRole::Atom && !self.flow.has_text() && (self.image_row || self.flow.has_only_pictures());
        if role == FrameRole::Item {
            self.flush();
            self.close_loose();
        } else if role == FrameRole::Atom {
            self.before_atom();
        } else {
            self.flush();
        }
        self.push_container(
            Container::Frame { frame: Frame { look, blocks: Vec::new(), link }, role, joins },
            alignment,
        );
    }

    pub(super) fn close_frame(&mut self) {
        self.flush();
        let trailing = self.take_space();
        let Some(Entry { container: Container::Frame { mut frame, role, joins }, .. }) = self.containers.pop() else {
            return;
        };
        let mut leading = Space::default();
        let mut carried = Space::default();
        match role {
            // A box with neither padding nor frame at an edge passes the margins inside it out, as
            // CSS margins collapse through it.
            FrameRole::Block | FrameRole::Item => {
                if frame.look.closes_bottom() {
                    push_space(&mut frame.blocks, trailing);
                } else {
                    carried = trailing;
                }
                if !frame.look.closes_top()
                    && let Some(Block::Space(space)) = frame.blocks.first()
                {
                    leading = *space;
                    frame.blocks.remove(0);
                }
            }
            FrameRole::Atom => push_space(&mut frame.blocks, trailing),
        }
        let empty = frame.blocks.is_empty() && !frame.look.paints() && frame.look.height.is_none();
        match role {
            FrameRole::Block => {
                self.add_space(leading);
                if !empty {
                    self.push_block(Block::Frame(frame));
                }
                self.add_space(carried);
            }
            FrameRole::Item => {
                if let Some(Entry { container: Container::Row { row, .. }, .. }) = self.containers.last_mut()
                    && !empty
                {
                    row.items.push(frame);
                }
            }
            FrameRole::Atom if empty => {}
            FrameRole::Atom => self.add_atoms(vec![Atom::Frame(frame)], joins),
        }
    }

    /// Opens a flexible row of `look`.
    pub(super) fn open_row(&mut self, mut look: Look, alignment: Alignment, declared: &Declared, font: f32) {
        self.flush();
        if alignment != self.alignment() {
            look.alignment = Some(alignment);
        }
        let row = Row {
            look,
            items: Vec::new(),
            wrap: declared.wrap.unwrap_or(false),
            justify: declared.justify.unwrap_or(Justify::Start),
            cross: declared.cross.unwrap_or(Cross::Stretch),
            gap: Px::new(declared.gap.and_then(|gap| gap.px(font)).unwrap_or(0.0)),
        };
        // A row that runs down is boxes on lines of their own: each its own line in the row's box.
        let row = if declared.column == Some(true) { Row { wrap: true, ..row } } else { row };
        self.push_container(Container::Row { row, loose: None }, alignment);
    }

    /// Ends what sat loose in the row being read as one of its boxes.
    fn close_loose(&mut self) {
        if let Some(Entry { container: Container::Row { row, loose }, .. }) = self.containers.last_mut()
            && let Some(frame) = loose.take()
            && !frame.blocks.is_empty()
        {
            row.items.push(frame);
        }
    }

    pub(super) fn close_row(&mut self) {
        self.flush();
        self.close_loose();
        let Some(Entry { container: Container::Row { row, .. }, .. }) = self.containers.pop() else { return };
        if !row.items.is_empty() {
            self.push_block(Block::Row(row));
        }
    }

    /// Opens a table of `look`, its cells padded and framed as its attributes say.
    pub(super) fn open_table(
        &mut self,
        tag: &Tag,
        mut look: Look,
        alignment: Alignment,
        declared: &Declared,
        font: f32,
    ) {
        self.flush();
        if alignment != self.alignment() {
            look.alignment = Some(alignment);
        }
        let attribute = |key: &str| tag.attribute(key).and_then(super::super::css::length);
        let spacing = match (declared.collapse, declared.spacing) {
            (Some(true), _) => 0.0,
            (_, Some(spacing)) => spacing.px(font).unwrap_or(0.0),
            _ => attribute("cellspacing").unwrap_or(2.0),
        };
        let border = attribute("border").filter(|width| *width > 0.0);
        let cells = CellDefaults {
            padding: Px::new(attribute("cellpadding").unwrap_or(1.0)),
            border: border.map(|_| Border { width: Px::new(1.0), color: Some(GRAY) }),
        };
        let table = Table { look, spacing: Px::new(spacing), rows: Vec::new() };
        self.push_container(Container::Table { table, caption: Vec::new(), cells, row: RowState::Between }, alignment);
    }

    pub(super) fn open_table_row(&mut self, styled: &style::Styled) {
        self.flush();
        self.take_space();
        if let Some(Entry { container: Container::Table { table, row, .. }, .. }) = self.containers.last_mut() {
            table.rows.push(Vec::new());
            *row = RowState::Open { vertical: styled.declared.vertical };
        }
    }

    pub(super) fn close_table_row(&mut self) {
        self.flush();
        if let Some(Entry { container: Container::Table { row, .. }, .. }) = self.containers.last_mut() {
            *row = RowState::Between;
        }
    }

    pub(super) fn open_cell(
        &mut self,
        name: &str,
        tag: &Tag,
        mut look: Look,
        alignment: Alignment,
        styled: &style::Styled,
    ) {
        self.flush();
        self.take_space();
        let span = |key: &str| {
            tag.attribute(key)
                .and_then(|n| n.trim().parse::<u32>().ok())
                .filter(|&n| n >= 1)
                .map_or(1, |n| n.min(u32::from(MAX_SPAN)) as u16)
        };
        if let Some(Entry {
            container: Container::Table { table, cells, row: RowState::Open { vertical }, .. },
            alignment: table_alignment,
            ..
        }) = self.containers.last_mut()
            && let Some(row) = table.rows.last_mut()
        {
            // Against the table's own alignment, not the cell before it's.
            if alignment != *table_alignment {
                look.alignment = Some(alignment);
            }
            let mut cell = cells.cell(look);
            cell.header = name == "th";
            cell.span = span("colspan");
            cell.rows =
                if tag.attribute("rowspan").is_some_and(|n| n.trim() == "0") { MAX_SPAN } else { span("rowspan") };
            cell.vertical = styled.declared.vertical.or(*vertical).unwrap_or_default();
            row.push(cell);
        }
    }

    pub(super) fn close_cell(&mut self) {
        self.flush();
        let trailing = self.take_space();
        push_space(self.target(), trailing);
    }

    pub(super) fn close_table(&mut self) {
        self.flush();
        let Some(Entry { container: Container::Table { mut table, caption, .. }, .. }) = self.containers.pop() else {
            return;
        };
        for block in caption {
            self.push_block(block);
        }
        table.rows.retain(|row| !row.is_empty());
        if !table.rows.is_empty() {
            self.push_block(Block::Table(table));
        }
    }

    pub(super) fn open_list(&mut self, name: &str, tag: &Tag) {
        let kind = match name {
            "ol" => {
                ListKind::Numbers { start: tag.attribute("start").and_then(|n| n.trim().parse().ok()).unwrap_or(1) }
            }
            _ => ListKind::Bullets,
        };
        self.push_container(Container::List { kind, items: Vec::new() }, self.alignment());
    }

    pub(super) fn open_item(&mut self) {
        self.take_space();
        if let Some(Entry { container: Container::List { items, .. }, .. }) = self.containers.last_mut() {
            items.push(Vec::new());
        }
    }

    pub(super) fn close_item(&mut self) {
        self.flush();
        self.take_space();
        if let Some(Entry { container: Container::List { items, .. }, .. }) = self.containers.last_mut()
            && let Some(item) = items.last_mut()
        {
            trim(item);
        }
    }

    pub(super) fn close_list(&mut self) {
        self.flush();
        let Some(Entry { container: Container::List { kind, mut items }, .. }) = self.containers.pop() else {
            return;
        };
        items.iter_mut().for_each(trim);
        items.retain(|item| !item.is_empty());
        if !items.is_empty() {
            self.push_block(Block::List(List { kind, items }));
        }
    }

    pub(super) fn close_quote(&mut self) {
        self.flush();
        if let Some(Entry { container: Container::Blocks(mut blocks), .. }) = self.containers.pop() {
            trim(&mut blocks);
            if !blocks.is_empty() {
                self.push_block(Block::Quote(blocks));
            }
        }
    }

    /// Opens a table's caption, which goes before it: across the table as the table is aligned,
    /// whatever cell came before it.
    pub(super) fn open_caption(&mut self) {
        self.flush();
        let alignment = self.containers.last().map_or_else(Alignment::default, |entry| entry.alignment);
        self.push_container(Container::Blocks(Vec::new()), alignment);
    }

    pub(super) fn close_caption(&mut self) {
        self.flush();
        if let Some(Entry { container: Container::Blocks(blocks), .. }) = self.containers.pop() {
            match self.containers.last_mut() {
                Some(Entry { container: Container::Table { caption, .. }, .. }) => caption.extend(blocks),
                _ => blocks.into_iter().for_each(|block| self.push_block(block)),
            }
        }
    }

    /// Closes the innermost container, whatever opened it: at the end of a page that left some
    /// open.
    pub(super) fn close_container(&mut self) {
        match self.containers.last().map(|entry| &entry.container) {
            Some(Container::Blocks(_)) => self.close_quote(),
            Some(Container::List { .. }) => self.close_list(),
            Some(Container::Table { .. }) => self.close_table(),
            Some(Container::Frame { .. }) => self.close_frame(),
            Some(Container::Row { .. }) => self.close_row(),
            None => {}
        }
    }
}

/// `space` at the end of `blocks`, when it is any.
fn push_space(blocks: &mut Vec<Block>, space: Space) {
    if !space.is_none() && !blocks.is_empty() {
        blocks.push(Block::Space(space));
    }
}
