//! The frame lines cells share (`border-collapse: collapse`): where two boxes meet, one line of the
//! two is drawn, half of it in each (CSS 2.1 §17.6.2).

use std::ops::Range;

use ore_core::document::{Border, Line, Look, Placed, Sides, Table};

use crate::{Edge, Fragment, Shown};

/// The line drawn on each side of each place of a table's grid.
#[derive(Debug)]
pub(super) struct Shared {
    columns: usize,
    rows: usize,
    /// Those down the table, row by row: before each column, and after the last.
    down: Vec<Border>,
    /// Those across it, row by row: above each row, and under the last.
    across: Vec<Border>,
}

impl Shared {
    pub fn of(table: &Table, cells: &[Placed<'_>], columns: usize, rows: usize) -> Self {
        let mut shared = Self {
            columns,
            rows,
            down: vec![Border::default(); (columns + 1) * rows],
            across: vec![Border::default(); columns * (rows + 1)],
        };
        // Cells first: of two lines alike, a cell's is drawn rather than its table's, and that of the
        // cell before rather than the next.
        for placed in cells {
            let border = &placed.cell.look.border;
            let right = placed.column + placed.columns;
            let bottom = placed.row + placed.rows;
            for row in placed.row..bottom {
                shared.meet_down(row, placed.column, border.left);
                shared.meet_down(row, right, border.right);
            }
            for column in placed.column..right {
                shared.meet_across(placed.row, column, border.top);
                shared.meet_across(bottom, column, border.bottom);
            }
        }
        let border = &table.look.border;
        for row in 0..rows {
            shared.meet_down(row, 0, border.left);
            shared.meet_down(row, columns, border.right);
        }
        for column in 0..columns {
            shared.meet_across(0, column, border.top);
            shared.meet_across(rows, column, border.bottom);
        }
        shared
    }

    fn meet_down(&mut self, row: usize, line: usize, border: Border) {
        let place = row * (self.columns + 1) + line;
        self.down[place] = stronger(self.down[place], border);
    }

    fn meet_across(&mut self, line: usize, column: usize, border: Border) {
        let place = line * self.columns + column;
        self.across[place] = stronger(self.across[place], border);
    }

    fn line_down(&self, row: usize, line: usize) -> Border {
        self.down[row * (self.columns + 1) + line]
    }

    fn line_across(&self, line: usize, column: usize) -> Border {
        self.across[line * self.columns + column]
    }

    /// Half of the widest line on each side of the cell, or the table, over `rows` and `columns`.
    pub fn around(&self, rows: Range<usize>, columns: Range<usize>) -> Sides<f32> {
        if rows.is_empty() || columns.is_empty() {
            return Sides::default();
        }
        let widest = |borders: &mut dyn Iterator<Item = Border>| {
            borders.map(|border| border.width.get()).fold(0.0, f32::max) / 2.0
        };
        Sides {
            top: widest(&mut columns.clone().map(|column| self.line_across(rows.start, column))),
            right: widest(&mut rows.clone().map(|row| self.line_down(row, columns.end))),
            bottom: widest(&mut columns.clone().map(|column| self.line_across(rows.end, column))),
            left: widest(&mut rows.clone().map(|row| self.line_down(row, columns.start))),
        }
    }

    /// The lines, each run of one drawn whole, in a table whose lines down it are `across` so far and
    /// whose lines across it are `down` so far.
    pub fn edges<'d>(&self, across: &[f32], down: &[f32]) -> Vec<Fragment<'d>> {
        let mut edges = Vec::new();
        let mut add = |at: [f32; 2], size: [f32; 2], border: Border| {
            if border.shows() {
                edges.push(Fragment::new(at, size, Shown::Edge(Edge { border })));
            }
        };
        for (line, middle) in down.iter().enumerate() {
            // Half of the widest line down the table that this one meets at its end `n`.
            let corner = |n: usize| {
                let above = line.checked_sub(1).map_or(0.0, |row| self.line_down(row, n).width.get());
                let below = if line < self.rows { self.line_down(line, n).width.get() } else { 0.0 };
                above.max(below) / 2.0
            };
            for (run, border) in runs(self.columns, |column| self.line_across(line, column)) {
                let width = border.width.get();
                // It goes on to the outer sides of those it meets, in whichever way its columns run.
                let ends = [run.start, run.end];
                let out = if across[ends[0]] <= across[ends[1]] { [-1.0, 1.0] } else { [1.0, -1.0] };
                let [a, b] = [0, 1].map(|end| across[ends[end]] + out[end] * corner(ends[end]));
                add([a.min(b), middle - width / 2.0], [(a - b).abs(), width], border);
            }
        }
        for (line, middle) in across.iter().enumerate() {
            for (run, border) in runs(self.rows, |row| self.line_down(row, line)) {
                let width = border.width.get();
                let [from, to] = [down[run.start], down[run.end]];
                add([middle - width / 2.0, from], [width, to - from], border);
            }
        }
        edges
    }
}

/// The runs of places, of so many, whose border `of` is the same.
fn runs(count: usize, of: impl Fn(usize) -> Border) -> Vec<(Range<usize>, Border)> {
    let mut runs: Vec<(Range<usize>, Border)> = Vec::new();
    for place in 0..count {
        let border = of(place);
        match runs.last_mut() {
            Some((run, last)) if *last == border => run.end = place + 1,
            _ => runs.push((place..place + 1, border)),
        }
    }
    runs
}

/// The one of two lines that meet that is drawn: the wider, or else the one of the stronger kind, or
/// else the first.
fn stronger(first: Border, second: Border) -> Border {
    let strength = |line: Line| match line {
        Line::Double => 7,
        Line::Solid => 6,
        Line::Dashed => 5,
        Line::Dotted => 4,
        Line::Ridge => 3,
        Line::Outset => 2,
        Line::Groove => 1,
        Line::Inset => 0,
    };
    let of = |border: Border| (border.width, strength(border.line));
    if of(second) > of(first) { second } else { first }
}

/// Leaves the frame of a cell, or of a table, of `look` to the lines it shares, where it is drawn.
pub(super) fn unframe(fragments: &mut [Fragment<'_>], look: &Look) {
    if let [Fragment { shown: Shown::Box(boxed), .. }] = fragments
        && std::ptr::eq(boxed.look, look)
    {
        boxed.border = Sides::default();
    }
}
