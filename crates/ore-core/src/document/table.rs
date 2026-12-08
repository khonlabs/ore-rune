//! A table as the page laid it out: rows of cells on a grid of columns, a cell over one column or
//! more and one row or more, whether it holds data or lays the page out.

use super::Block;
use super::look::{Length, Look, Px, VerticalAlign};

/// The most columns or rows a cell spans, as a browser caps `colspan` and `rowspan`.
pub const MAX_SPAN: u16 = 1000;

/// A table: its own box, the room between its cells, the widths its columns were given and its
/// rows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Table {
    pub look: Look,
    /// The room between cells and around them, inside the table's frame (`cellspacing`).
    pub spacing: Px,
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

    /// The width each column was given, by place: the widest a one-column cell in it asks for in
    /// pixels, else the largest share; `None` where no cell says.
    pub fn column_widths(&self) -> Vec<Option<Length>> {
        let placed = self.placed();
        let columns = placed.iter().map(|placed| placed.column + placed.columns).max().unwrap_or(0);
        let mut widths: Vec<Option<Length>> = vec![None; columns];
        for placed in placed.iter().filter(|placed| placed.columns == 1) {
            let Some(asked) = placed.cell.look.width else { continue };
            let width = &mut widths[placed.column];
            *width = Some(match (*width, asked) {
                (Some(Length::Px(had)), Length::Px(new)) => Length::Px(had.max(new)),
                (Some(Length::Px(had)), Length::Percent(_)) => Length::Px(had),
                (Some(Length::Percent(had)), Length::Percent(new)) => Length::Percent(had.max(new)),
                (_, asked) => asked,
            });
        }
        widths
    }
}

#[cfg(test)]
mod tests;
