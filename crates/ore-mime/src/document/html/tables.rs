//! Reading a table (`<table>`, `<thead>`, `<tbody>`, `<tfoot>`, `<colgroup>`, `<col>`, `<tr>`,
//! `<td>`, `<th>`, `<caption>` and `display: table-*`) into a [`Table`].
//!
//! Row groups, column groups and rows are phases of the table itself rather than boxes in it: what
//! their styles say falls to their cells. A cell with no row open starts one.

use ore_core::document::{Border, Cell, Color, Layer, Length, Look, MAX_SPAN, Sides, Sizing, Table, VerticalAlign};

use super::super::tree::Tag;

/// Which section of a table rows are in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Section {
    /// The first is above every other row, wherever it was written.
    Head,
    #[default]
    Body,
    /// Under every other row.
    Foot,
}

/// What a row or a group of rows gives its cells.
#[derive(Clone, Debug, Default)]
pub(super) struct RowLook {
    fill: Option<Color>,
    layers: Vec<Layer>,
    border: Sides<Border>,
    height: Option<Length>,
    vertical: Option<VerticalAlign>,
}

impl RowLook {
    pub fn new(look: Look, vertical: Option<VerticalAlign>) -> Self {
        Self { fill: look.fill, layers: look.layers, border: look.border, height: look.height, vertical }
    }
}

/// The group of columns being read: how many it spans, and what they are, until a column in it says.
#[derive(Clone, Copy, Debug)]
struct ColumnGroup {
    span: u16,
    column: Column,
    is_named: bool,
}

/// What a column says of the cells in it.
#[derive(Clone, Copy, Debug, Default)]
struct Column {
    width: Option<Length>,
    fill: Option<Color>,
}

/// A table still open.
#[derive(Debug, Default)]
pub(super) struct TableParts {
    /// Its box, its caption and what it says of its cells; its rows are kept by section.
    pub table: Table,
    head: Vec<Vec<Cell>>,
    body: Vec<Vec<Cell>>,
    foot: Vec<Vec<Cell>>,
    /// The group of rows open, with the row it starts at in its section.
    group: Option<(Section, RowLook, usize)>,
    /// The row open, which cells go on.
    row: Option<RowLook>,
    columns: Vec<Column>,
    column_group: Option<ColumnGroup>,
}

impl TableParts {
    pub fn new(table: Table) -> Self {
        Self { table, ..Self::default() }
    }

    fn rows(&mut self) -> &mut Vec<Vec<Cell>> {
        match self.group.as_ref().map(|(section, ..)| *section) {
            Some(Section::Head) => &mut self.head,
            Some(Section::Foot) => &mut self.foot,
            Some(Section::Body) | None => &mut self.body,
        }
    }

    pub fn open_group(&mut self, section: Section, look: RowLook) {
        self.close_group();
        // One head stands above the rest; another is rows like any.
        let section = if section == Section::Head && !self.head.is_empty() { Section::Body } else { section };
        self.group = Some((section, look, 0));
        let first = self.rows().len();
        self.group.iter_mut().for_each(|group| group.2 = first);
    }

    pub fn close_group(&mut self) {
        self.close_row();
        let Some((_, look, first)) = &self.group else { return };
        let (border, first, collapse) = (look.border, *first, self.table.collapse);
        if collapse {
            let rows = &mut self.rows()[first..];
            let last = rows.len().saturating_sub(1);
            for (n, row) in rows.iter_mut().enumerate() {
                frame_row(row, border, (n == 0, n == last));
            }
        }
        self.group = None;
    }

    pub fn open_row(&mut self, look: RowLook) {
        self.close_column_group();
        self.close_row();
        self.rows().push(Vec::new());
        self.row = Some(look);
    }

    pub fn close_row(&mut self) {
        let Some(look) = self.row.take() else { return };
        let collapse = self.table.collapse;
        let Some(row) = self.rows().last_mut() else { return };
        // As a box's blocks are ([`Stack::finish`](super::stack::Stack::finish)).
        row.shrink_to_fit();
        if collapse {
            frame_row(row, look.border, (true, true));
        }
    }

    /// What the row and the group a cell opens in say of where its content sits down it.
    pub fn vertical(&self) -> Option<VerticalAlign> {
        let of_group = self.group.as_ref().and_then(|(_, look, _)| look.vertical);
        self.row.as_ref().and_then(|row| row.vertical).or(of_group)
    }

    /// Adds `cell`, closed, to the row open, or to one of its own.
    pub fn add_cell(&mut self, mut cell: Cell) {
        if self.row.is_none() {
            self.open_row(RowLook::default());
        }
        let look = &mut cell.look;
        let around = self.row.iter().chain(self.group.iter().map(|(_, look, _)| look));
        for painted in around.filter(|around| around.fill.is_some() || !around.layers.is_empty()) {
            if look.fill.is_none() && look.layers.is_empty() {
                (look.fill, look.layers) = (painted.fill, painted.layers.clone());
            }
        }
        if let Some(height) = self.row.as_ref().and_then(|row| row.height).and_then(Length::fixed) {
            // A row is as tall as its cells' whole boxes.
            let inside = |length: Length| length.fixed().unwrap_or(0.0);
            let lines = look.border.top.width.get() + look.border.bottom.width.get();
            let around = match look.sizing {
                Sizing::Content => inside(look.padding.top) + inside(look.padding.bottom) + lines,
                Sizing::Border => 0.0,
            };
            let least = (height - around).max(0.0);
            if look.height.is_none_or(|own| own.fixed().is_some_and(|own| own < least)) {
                look.height = Some(Length::px(least));
            }
        }
        if let Some(row) = self.rows().last_mut() {
            row.push(cell);
        }
    }

    pub fn open_column_group(&mut self, tag: &Tag, look: &Look) {
        self.close_column_group();
        self.column_group = Some(ColumnGroup { span: span(tag, "span"), column: column(look), is_named: false });
    }

    pub fn add_column(&mut self, tag: &Tag, look: &Look) {
        let own = column(look);
        let around = self.column_group.as_mut().map(|group| {
            group.is_named = true;
            group.column
        });
        let around = around.unwrap_or_default();
        let column = Column { width: own.width.or(around.width), fill: own.fill.or(around.fill) };
        self.push_columns(span(tag, "span"), column);
    }

    pub fn close_column_group(&mut self) {
        if let Some(group) = self.column_group.take()
            && !group.is_named
        {
            self.push_columns(group.span, group.column);
        }
    }

    fn push_columns(&mut self, span: u16, column: Column) {
        let room = usize::from(MAX_SPAN).saturating_sub(self.columns.len());
        self.columns.extend(std::iter::repeat_n(column, usize::from(span).min(room)));
    }

    /// The table, whole: its head above its other rows and its foot below them.
    pub fn finish(mut self) -> Table {
        self.close_column_group();
        self.close_group();
        let mut table = self.table;
        table.rows = self.head;
        table.rows.append(&mut self.body);
        table.rows.append(&mut self.foot);
        // A row with no cells shows nothing, but a cell from a row above may cover it.
        if !table.rows.iter().flatten().any(|cell| cell.rows > 1) {
            table.rows.retain(|row| !row.is_empty());
        } else if table.rows.iter().all(Vec::is_empty) {
            table.rows.clear();
        }
        table.columns = self.columns.iter().map(|column| column.width).collect();
        if self.columns.iter().any(|column| column.fill.is_some()) {
            let at: Vec<usize> = table.placed().iter().map(|placed| placed.column).collect();
            for (cell, at) in table.rows.iter_mut().flatten().zip(at) {
                let fill = self.columns.get(at).and_then(|column| column.fill);
                if cell.look.layers.is_empty() {
                    cell.look.fill = cell.look.fill.or(fill);
                }
            }
        }
        table
    }
}

fn column(look: &Look) -> Column {
    Column { width: look.width.and_then(|width| width.length()), fill: look.fill }
}

/// How many columns or rows the attribute `key` has a cell or a column span: a `rowspan` of 0 is
/// every row left.
pub(super) fn span(tag: &Tag, key: &str) -> u16 {
    let value = tag.attribute(key).unwrap_or_default().trim();
    if key == "rowspan" && value == "0" {
        return MAX_SPAN;
    }
    value.parse::<u32>().ok().filter(|n| *n >= 1).map_or(1, |n| n.min(u32::from(MAX_SPAN)) as u16)
}

/// Gives the cells of `row` the frame lines of the box around them, where they have none of their
/// own and stand at its edge: `ends` are whether the row is its first and its last.
fn frame_row(row: &mut [Cell], border: Sides<Border>, ends: (bool, bool)) {
    let last = row.len().saturating_sub(1);
    for (n, cell) in row.iter_mut().enumerate() {
        let own = &mut cell.look.border;
        for (side, around, at_edge) in [
            (&mut own.top, border.top, ends.0),
            (&mut own.bottom, border.bottom, ends.1),
            (&mut own.left, border.left, n == 0),
            (&mut own.right, border.right, n == last),
        ] {
            if at_edge && around.shows() && !side.shows() {
                *side = around;
            }
        }
    }
}

#[cfg(test)]
mod tests;
