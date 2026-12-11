//! A table as the page laid it out: rows of cells on a grid of columns, a cell over one column or
//! more and one row or more, whether it holds data or lays the page out.

use super::Block;
use super::look::{Length, Look, Px, VerticalAlign};

/// The most columns or rows a cell spans, as a browser caps `colspan` and `rowspan`.
pub const MAX_SPAN: u16 = 1000;

/// A table: its own box, the room between its cells, whether its cells share frame lines, the
/// widths `<col>` elements gave its columns, and its rows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Table {
    pub look: Look,
    /// The room between cells and around them, inside the table's frame (`cellspacing`).
    pub spacing: Px,
    /// Whether touching cells share one frame line (`border-collapse: collapse`).
    pub collapse: bool,
    /// Widths declared on the table's `<col>` / `<colgroup>` elements, by column index.
    pub col_widths: Vec<Option<Length>>,
    pub rows: Vec<Vec<Cell>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cell {
    pub look: Look,
    pub blocks: Vec<Block>,
    /// A heading for its row or column.
    pub header: bool,
    /// How many columns it takes up, at least 1.
    pub span: u16,
    /// How many rows it takes up, at least 1.
    pub rows: u16,
    pub vertical: VerticalAlign,
}

impl Cell {
    /// A cell of one column and one row holding `blocks`.
    pub fn new(blocks: Vec<Block>) -> Self {
        Self { blocks, span: 1, rows: 1, ..Self::default() }
    }

    /// Whether it holds anything that takes room across it: more than room between blocks and
    /// lines of nothing but spaces, as a cell written to keep columns apart holds.
    pub fn holds(&self) -> bool {
        self.blocks.iter().any(|block| match block {
            Block::Space(_) => false,
            Block::Paragraph(text) => !text.pictures().is_empty() || !text.content().trim().is_empty(),
            _ => true,
        })
    }
}

/// How wide a table's page says one of its columns is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ColumnWidth {
    /// The width its cells ask for.
    Set(Length),
    /// No cell asks for one, and its cells hold something: as wide as what they hold.
    Content,
    /// No cell asks for one, and none holds anything: room the page left beside its columns.
    Empty,
}

/// Where a cell sits on its table's grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placed<'a> {
    pub cell: &'a Cell,
    pub column: usize,
    pub columns: usize,
    pub row: usize,
    pub rows: usize,
}

impl Table {
    /// Each cell where it sits, row by row, as a browser places them: a cell takes the first
    /// column of its row that no cell from a row above still covers, and a cell over several rows
    /// reaches no further than the table's last row.
    pub fn placed(&self) -> Vec<Placed<'_>> {
        let mut placed = Vec::new();
        // How many more rows each column stays covered for, by cells from rows above.
        let mut covered: Vec<usize> = Vec::new();
        let last_row = self.rows.len();
        for (row, cells) in self.rows.iter().enumerate() {
            let mut column = 0;
            for cell in cells {
                while covered.get(column).is_some_and(|&rows| rows > 0) {
                    column += 1;
                }
                let columns = usize::from(cell.span.clamp(1, MAX_SPAN));
                let rows = usize::from(cell.rows.clamp(1, MAX_SPAN)).min(last_row - row);
                if covered.len() < column + columns {
                    covered.resize(column + columns, 0);
                }
                covered[column..column + columns].iter_mut().for_each(|left| *left = (*left).max(rows));
                placed.push(Placed { cell, column, columns, row, rows });
                column += columns;
            }
            covered.iter_mut().for_each(|left| *left = left.saturating_sub(1));
        }
        placed
    }

    /// How many columns its grid has.
    pub fn columns(&self) -> usize {
        self.placed().iter().map(|placed| placed.column + placed.columns).max().unwrap_or(0)
    }

    /// How wide each column is, by place, as `<col>` elements and the cells over that column alone
    /// say: a percentage share wins where declared, else the widest pixel width asked for; where
    /// none asks, whether any cell holds something.
    pub fn column_widths(&self) -> Vec<ColumnWidth> {
        let placed = self.placed();
        let columns = placed.iter().map(|placed| placed.column + placed.columns).max().unwrap_or(0);
        let mut widths: Vec<ColumnWidth> = (0..columns)
            .map(|col| self.col_widths.get(col).copied().flatten().map_or(ColumnWidth::Empty, ColumnWidth::Set))
            .collect();
        for placed in placed.iter().filter(|placed| placed.columns == 1) {
            let width = &mut widths[placed.column];
            *width = merge_column_width(*width, placed.cell.look.width, placed.cell.holds());
        }
        widths
    }
}

fn merge_column_width(current: ColumnWidth, asked: Option<Length>, holds: bool) -> ColumnWidth {
    match (current, asked) {
        (ColumnWidth::Set(Length::Px(had)), Some(Length::Px(new))) => ColumnWidth::Set(Length::Px(had.max(new))),
        (ColumnWidth::Set(Length::Percent(had)), Some(Length::Percent(new))) => {
            ColumnWidth::Set(Length::Percent(had.max(new)))
        }
        (ColumnWidth::Set(Length::Px(had)), _) => ColumnWidth::Set(Length::Px(had)),
        (_, Some(asked)) => ColumnWidth::Set(asked),
        (ColumnWidth::Empty, None) if holds => ColumnWidth::Content,
        (width, None) => width,
    }
}

#[cfg(test)]
mod tests;
