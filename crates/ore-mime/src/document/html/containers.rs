//! What gathers blocks while its element is open: a box, a flexible row, a table, a list or a
//! quote; and the room between blocks, which margins leave and which meets as CSS margins do.

use ore_core::document::{
    Alignment, Atom, Block, Cross, Frame, Href, Justify, Length, List, ListKind, Look, Px, Row, Space, Style,
    VerticalAlign,
};

use super::super::css::{Declared, Dimension};
use super::super::flow::Flow;
use super::super::tree::Tag;
use super::style;
use super::tables::{GroupKind, TableContainer};
use super::{Builder, Kind};

/// What a box is to what holds it.
#[derive(Debug)]
pub(super) enum FrameRole {
    /// On lines of its own.
    Block,
    /// Set in a line of text, as wide as its content.
    Atom,
    /// Single-line inline-block badge or pill standing directly among words of a line.
    Badge { outer: Box<Flow> },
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
    Table(TableContainer),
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

/// A container, the room waiting to go before the next block in it, and where content sits
/// across it.
#[derive(Debug)]
pub(super) struct Entry {
    pub container: Container,
    space: Space,
    alignment: Alignment,
}

impl Entry {
    /// Where the next block goes: the last item or cell, made when there is none yet.
    fn blocks(&mut self) -> &mut Vec<Block> {
        let align = self.alignment;
        match &mut self.container {
            Container::Blocks(blocks) => blocks,
            Container::List { items, .. } => {
                if items.is_empty() {
                    items.push(Vec::new());
                }
                let last = items.len() - 1;
                &mut items[last]
            }
            Container::Table(table) => table.blocks(align),
            Container::Frame { frame, .. } => &mut frame.blocks,
            Container::Row { loose, .. } => &mut loose.get_or_insert_with(Frame::default).blocks,
        }
    }

    /// Where content sits across where the next block goes: across a table's open cell (never a
    /// closed cell from an earlier row), else the active row, row-group or container.
    fn alignment(&self) -> Alignment {
        match &self.container {
            Container::Table(table) => table.alignment(self.alignment),
            _ => self.alignment,
        }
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
        matches!(self.containers.last(), Some(Entry { container: Container::Table(_), .. }))
    }

    /// Whether the innermost container is a table with no cell open yet (`<table>`, `<thead>`,
    /// `<tbody>`, `<tfoot>` or `<tr>`).
    pub(super) fn in_table_structure(&self) -> bool {
        matches!(self.containers.last(), Some(Entry { container: Container::Table(t), .. }) if !t.in_cell())
    }

    /// Ensures an anonymous table cell is open before placing a non-table block directly inside a
    /// CSS `display: table` or `display: table-row` container.
    pub(super) fn ensure_table_cell(&mut self) {
        if let Some(Entry { container: Container::Table(t), alignment, .. }) = self.containers.last_mut()
            && !t.in_cell()
        {
            let _ = t.blocks(*alignment);
        }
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
            Some(entry) => entry.blocks(),
            None => &mut self.root,
        }
    }

    /// Takes the room waiting in the innermost container: what comes after its last block.
    fn take_space(&mut self) -> Space {
        self.containers.last_mut().map_or_else(Space::default, |entry| std::mem::take(&mut entry.space))
    }

    /// Opens a box of `look` around what comes next, in `role`.
    pub(super) fn open_frame(
        &mut self,
        mut look: Look,
        alignment: Alignment,
        role: FrameRole,
        link: Option<Href>,
        vertical: Option<VerticalAlign>,
    ) {
        if alignment != self.alignment() {
            look.alignment = Some(alignment);
        }
        // A box in a line joins the row of pictures and boxes before it on its line, those still
        // waiting to see whether words join them included.
        let joins =
            matches!(role, FrameRole::Atom) && !self.flow.has_text() && (self.image_row || self.flow.has_only_atoms());
        match role {
            FrameRole::Item => {
                self.flush();
                self.close_loose();
            }
            FrameRole::Atom => self.before_atom(),
            FrameRole::Block | FrameRole::Badge { .. } => self.flush(),
        }
        self.push_container(
            Container::Frame { frame: Frame { look, blocks: Vec::new(), link, vertical }, role, joins },
            alignment,
        );
    }

    /// Opens an inline badge or pill (`display: inline-block`), saving the surrounding paragraph's
    /// [`Flow`] so the badge stays among the words on its line when it closes.
    pub(super) fn open_badge(
        &mut self,
        mut look: Look,
        alignment: Alignment,
        link: Option<Href>,
        vertical: Option<VerticalAlign>,
    ) {
        if alignment != self.alignment() {
            look.alignment = Some(alignment);
        }
        let link = link.or_else(|| self.flow.link().cloned());
        let outer = Box::new(std::mem::take(&mut self.flow));
        self.push_container(
            Container::Frame {
                frame: Frame { look, blocks: Vec::new(), link, vertical },
                role: FrameRole::Badge { outer },
                joins: false,
            },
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
            FrameRole::Atom | FrameRole::Badge { .. } => push_space(&mut frame.blocks, trailing),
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
            FrameRole::Badge { outer } => {
                self.flow = *outer;
                if empty {
                    return;
                }
                let single_line = matches!(
                    frame.blocks.as_slice(),
                    [Block::Paragraph(t)]
                        if !t.content().contains('\n') && t.pictures().is_empty() && t.boxes().is_empty()
                );
                if single_line {
                    self.flow.inline_box(frame);
                } else {
                    let joins = !self.flow.has_text() && (self.image_row || self.flow.has_only_atoms());
                    self.before_atom();
                    self.add_atoms(vec![Atom::Frame(frame)], joins);
                }
            }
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
    pub(super) fn open_table(&mut self, tag: &Tag, look: Look, alignment: Alignment, declared: &Declared, font: f32) {
        self.flush();
        let parent_alignment = self.alignment();
        let container = TableContainer::new(tag, look, alignment, parent_alignment, declared, font);
        self.push_container(Container::Table(container), alignment);
    }

    pub(super) fn open_table_group(
        &mut self,
        kind: GroupKind,
        look: &Look,
        alignment: Alignment,
        styled: &style::Styled,
    ) {
        self.flush();
        self.take_space();
        if let Some(Entry { container: Container::Table(table), .. }) = self.containers.last_mut() {
            table.open_group(kind, look, alignment, styled.declared.vertical);
        }
    }

    pub(super) fn close_table_group(&mut self) {
        self.flush();
        self.take_space();
        if let Some(Entry { container: Container::Table(table), .. }) = self.containers.last_mut() {
            table.close_group();
        }
    }

    pub(super) fn open_colgroup(&mut self, tag: &Tag, styled: &style::Styled, text: Style) {
        self.flush();
        let look = col_look(&styled.declared, style::font_px(text));
        if let Some(Entry { container: Container::Table(table), .. }) = self.containers.last_mut() {
            table.open_colgroup(tag, &look);
        }
    }

    pub(super) fn close_colgroup(&mut self) {
        if let Some(Entry { container: Container::Table(table), .. }) = self.containers.last_mut() {
            table.close_colgroup();
        }
    }

    pub(super) fn table_col(&mut self, tag: &Tag, styled: &style::Styled, text: Style) {
        let look = col_look(&styled.declared, style::font_px(text));
        if let Some(Entry { container: Container::Table(table), .. }) = self.containers.last_mut() {
            table.add_col(tag, &look);
        }
    }

    pub(super) fn open_table_row(&mut self, look: &Look, alignment: Alignment, styled: &style::Styled) {
        self.flush();
        self.take_space();
        if let Some(Entry { container: Container::Table(table), .. }) = self.containers.last_mut() {
            table.open_row(look, alignment, styled.declared.vertical);
        }
    }

    pub(super) fn close_table_row(&mut self) {
        self.flush();
        self.take_space();
        if let Some(Entry { container: Container::Table(table), .. }) = self.containers.last_mut() {
            table.close_row();
        }
    }

    pub(super) fn open_cell(
        &mut self,
        name: &str,
        tag: &Tag,
        look: Look,
        alignment: Alignment,
        styled: &style::Styled,
    ) {
        self.flush();
        self.take_space();
        if let Some(Entry { container: Container::Table(table), alignment: table_alignment, .. }) =
            self.containers.last_mut()
        {
            table.open_cell(name == "th", tag, look, alignment, styled.declared.vertical, *table_alignment);
        }
    }

    pub(super) fn close_cell(&mut self) {
        self.flush();
        let trailing = self.take_space();
        if matches!(self.containers.last(), Some(Entry { container: Container::Table(t), .. }) if t.in_cell()) {
            push_space(self.target(), trailing);
        }
        if let Some(Entry { container: Container::Table(table), .. }) = self.containers.last_mut() {
            table.close_cell();
        }
    }

    pub(super) fn close_table(&mut self) {
        self.flush();
        let Some(Entry { container: Container::Table(table), .. }) = self.containers.pop() else {
            return;
        };
        let (built, caption) = table.finish();
        for block in caption {
            self.push_block(block);
        }
        if let Some(table) = built {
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
                Some(Entry { container: Container::Table(table), .. }) => table.caption.extend(blocks),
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
            Some(Container::Table(_)) => self.close_table(),
            Some(Container::Frame { .. }) => self.close_frame(),
            Some(Container::Row { .. }) => self.close_row(),
            None => {}
        }
    }
}

fn col_look(declared: &Declared, font: f32) -> Look {
    let width = match declared.width {
        Some(Dimension::Percent(percent)) => Some(Length::percent(percent)),
        Some(Dimension::Auto) | None => None,
        Some(dim) => dim.px(font).map(|px| Length::px(px.max(0.0))),
    };
    Look { width, ..Look::default() }
}

/// `space` at the end of `blocks`, when it is any.
fn push_space(blocks: &mut Vec<Block>, space: Space) {
    if !space.is_none() && !blocks.is_empty() {
        blocks.push(Block::Space(space));
    }
}
