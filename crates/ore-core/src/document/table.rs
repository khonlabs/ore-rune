//! A table as the page laid it out: rows of cells on a grid of columns, a cell over one column or
//! more and one row or more, whether it holds data or lays the page out.

use super::look::{Length, Look, VerticalAlign};
use super::{Block, Gap};

/// The most columns or rows a cell spans, as a browser caps `colspan` and `rowspan`.
pub const MAX_SPAN: u16 = 1000;

/// A table: its own box, the room between its cells, whether its cells share frame lines, the
/// widths its columns are given, and its rows.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Table {
    pub look: Look,
    /// The room between cells and around them, inside the table's frame (`cellspacing`).
    pub spacing: Gap,
    /// Whether touching cells share one frame line (`border-collapse: collapse`).
    pub collapse: bool,
    /// Whether its columns are as wide as its first row says, whatever its cells hold
    /// (`table-layout: fixed`).
    pub fixed: bool,
    /// Widths declared on the table's `<col>` / `<colgroup>` elements, by column index.
    pub columns: Vec<Option<Length>>,
    /// What stands over it, as wide as it is (`<caption>`).
    pub caption: Vec<Block>,
    pub rows: Vec<Vec<Cell>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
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
}

/// Where a cell sits on its table's grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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
    pub fn width(&self) -> usize {
        self.placed().iter().map(|placed| placed.column + placed.columns).max().unwrap_or(0)
    }
}

#[cfg(test)]
mod tests;
