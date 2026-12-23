//! Tables: cells on a grid of columns and rows, laid out as browsers do (CSS Tables 3): how wide each
//! column is from what its cells ask and the room the table has ([`columns`]), how tall each row
//! from its cells ([`rows`]), and the frame lines cells share ([`collapse`]).

mod collapse;
mod columns;
mod rows;

use ore_core::document::{Block, Cell, Extent, Length, Table, VerticalAlign};

use crate::boxes::{Case, Edges, Size, in_order, outer};
use crate::engine::{Engine, Laid, NEAR, Room, Setting};
use crate::thing::Thing;
use crate::wide::Wide;

use collapse::Shared;

/// A table's cells, each at its place on its grid.
pub(in crate::tables) struct Sheet<'d> {
    pub table: &'d Table,
    pub cells: Vec<Placed<'d>>,
    pub columns: usize,
    pub rows: usize,
    /// The room between columns and between rows, and around them.
    pub spacing: [f32; 2],
    pub edges: Edges,
    /// The frame lines its cells share, where they do.
    pub shared: Option<Shared>,
}

/// A cell at its place.
#[derive(Clone, Copy)]
pub(super) struct Placed<'d> {
    pub cell: &'d Cell,
    pub column: usize,
    pub columns: usize,
    pub row: usize,
    pub rows: usize,
    pub edges: Edges,
    /// What `edges` take across it before anything says how wide its table is, when its shares of
    /// that are of nothing: what its column is asked for is measured so.
    pub bare: f32,
}

impl<'d> Sheet<'d> {
    /// `table` made `width` wide in a room `around` wide.
    fn of(table: &'d Table, width: f32, around: f32) -> Self {
        let placed = table.placed();
        let columns = placed.iter().map(|placed| placed.column + placed.columns).max().unwrap_or(0);
        let rows = table.rows.len();
        let shared = table.collapse.then(|| Shared::of(table, &placed, columns, rows));
        let (edges, spacing) = match &shared {
            Some(shared) => (Edges { border: shared.around(0..rows, 0..columns), ..Edges::default() }, [0.0; 2]),
            None => {
                let spacing = [table.spacing.across, table.spacing.down].map(|room| room.get().max(0.0));
                (Edges::of(&table.look, around), spacing)
            }
        };
        // What a cell keeps round its words in shares is of its row.
        let row = (width - edges.across() - 2.0 * spacing[0]).max(0.0);
        let cells = placed
            .into_iter()
            .map(|placed| {
                let ore_core::document::Placed { cell, column, columns, row: first, rows } = placed;
                let shared = shared.as_ref().map(|shared| shared.around(first..first + rows, column..column + columns));
                let [edges, bare] = [row, 0.0].map(|width| {
                    let own = Edges::of(&cell.look, width);
                    Edges { border: shared.unwrap_or(own.border), ..own }
                });
                Placed { cell, column, columns, row: first, rows, edges, bare: bare.across() }
            })
            .collect();
        Self { table, cells, columns, rows, spacing, edges, shared }
    }

    /// The room that isn't its columns': its frame, its padding, and the room between them.
    fn around(&self) -> f32 {
        self.edges.across() + self.spacing[0] * if self.columns == 0 { 0.0 } else { self.columns as f32 + 1.0 }
    }

    /// Whether its columns are as wide as it says, whatever is in them.
    fn is_fixed(&self) -> bool {
        self.table.fixed && self.table.look.width.is_some_and(|width| width.length().is_some())
    }
}

impl<'d> Engine<'d, '_> {
    /// How wide `table` asks to be, from the outer edges of its frame, whatever width it is given.
    pub fn table_asks(&self, table: &'d Table) -> Wide {
        let sheet = Sheet::of(table, 0.0, 0.0);
        let columns = self.columns(&sheet);
        let caption = self.asks_blocks(&table.caption);
        let wide = columns::asks(&columns).plus(sheet.around());
        // One whose columns are as wide as a share of its room says takes all it can have.
        let is_share = table.look.width.and_then(Extent::length).is_some_and(Length::is_share);
        let most = if sheet.is_fixed() && is_share { columns::ENDLESS } else { wide.most };
        Wide { least: wide.least.max(caption.least), most: most.max(caption.least) }
    }

    /// Whether anything in `blocks` is as tall as a share of what they are in.
    fn leans(&self, blocks: &[Block]) -> bool {
        blocks.iter().filter_map(|block| Thing::of(block, &self.manner)).any(|thing| {
            let look = thing.look();
            let is_share = |length: Option<Length>| length.is_some_and(Length::is_share);
            is_share(look.height) || is_share(look.min_height)
        })
    }

    /// How wide the cell `placed` asks to be.
    fn cell_asks(&self, placed: &Placed<'d>) -> Wide {
        let look = &placed.cell.look;
        let key: *const ore_core::document::Look = look;
        if let Some(asked) = self.asked.borrow().get(&key) {
            return *asked;
        }
        let wide = self.asks_blocks(&placed.cell.blocks).plus(placed.bare);
        self.asked.borrow_mut().insert(key, wide);
        wide
    }

    /// `table` made `size`, its caption over it.
    pub fn table(&self, table: &'d Table, size: Size, room: Room, setting: Setting) -> Laid<'d> {
        let sheet = Sheet::of(table, size.width, room.width);
        let width = size.width;
        let mut laid = Laid::default();
        let mut top = 0.0;
        if !table.caption.is_empty() {
            let caption = self.inside(&table.caption, Room { width, height: None }, setting);
            top = caption.size[1];
            laid.add_aside(caption, [0.0, 0.0]);
        }
        let columns = self.columns(&sheet);
        let widths = columns::share(&columns, (width - sheet.around()).max(0.0), sheet.is_fixed());
        let height = size.height.map(|height| (height - top).max(0.0));
        let case = Case::with(sheet.edges, &table.look, Size { width, height }, room);
        let boxed = self.sheet(&sheet, &widths, &case, setting);
        let height = boxed.size[1];
        laid.add(boxed, [0.0, top]);
        laid.last = laid.first;
        laid.size = [width, top + height];
        laid
    }

    /// The table's own box, its columns `widths` wide.
    fn sheet(&self, sheet: &Sheet<'d>, widths: &[f32], case: &Case, setting: Setting) -> Laid<'d> {
        let [across, down] = sheet.spacing;
        let mut lefts = starts(widths, across);
        let is_reversed = setting.is_right_to_left();
        if is_reversed {
            // Its first column is at the right.
            let whole = widths.iter().sum::<f32>() + across * (widths.len() as f32 + 1.0);
            lefts.iter_mut().zip(widths).for_each(|(left, width)| *left = whole - *left - width);
        }
        let contents: Vec<(Laid<'d>, f32)> = sheet
            .cells
            .iter()
            .map(|placed| {
                let width = span(widths, placed.column..placed.column + placed.columns, across);
                let inner = Room { width: (width - placed.edges.across()).max(0.0), height: None };
                (self.inside(&placed.cell.blocks, inner, setting.within(&placed.cell.look)), width)
            })
            .collect();
        let rows = rows::rows(sheet, &contents, case);
        let heights: Vec<f32> = rows.iter().map(|row| row.height).collect();
        let tops = starts(&heights, down);

        let mut content = Laid::default();
        for (placed, (laid, width)) in sheet.cells.iter().zip(contents) {
            let height = span(&heights, placed.row..placed.row + placed.rows, down);
            let columns = &lefts[placed.column..placed.column + placed.columns];
            let at = [columns.iter().copied().fold(f32::MAX, f32::min), tops[placed.row]];
            let row = &rows[placed.row];
            let boxed = self.cell(placed, laid, [width, height], row.baseline, setting, sheet.shared.is_some());
            if placed.row == 0 {
                content.first = content.first.or((row.baseline > 0.0).then_some(at[1] + row.baseline));
            }
            let first = content.first;
            content.add_aside(boxed, at);
            content.first = first;
        }
        if let Some(shared) = &sheet.shared {
            content.fragments.extend(shared.edges(&lines(&lefts, widths, is_reversed), &lines(&tops, &heights, false)));
        }
        let inner = tops.last().zip(heights.last()).map_or(0.0, |(top, height)| top + height + down);
        let height = case.tall(inner);
        let mut boxed = self.enclose(&sheet.table.look, None, case, height, content);
        if sheet.shared.is_some() {
            collapse::unframe(&mut boxed.fragments, &sheet.table.look);
        }
        boxed
    }

    /// The cell `placed`, `content` in it, made `size`: its first line on the row's `baseline` where
    /// it stands by that.
    fn cell(
        &self,
        placed: &Placed<'d>,
        content: Laid<'d>,
        size: [f32; 2],
        baseline: f32,
        setting: Setting,
        is_shared: bool,
    ) -> Laid<'d> {
        let Placed { cell, edges, .. } = placed;
        let inner = [size[0] - edges.across(), size[1] - edges.down()].map(|side| side.max(0.0));
        let mut content = content;
        // What is as tall as its cell, or a share of it, waited for the cell's row.
        if inner[1] > content.size[1] + NEAR && self.leans(&cell.blocks) && self.may_go_again() {
            let room = Room { width: inner[0], height: Some(inner[1]) };
            content = self.inside(&cell.blocks, room, setting.within(&cell.look));
        }
        let left = inner[1] - content.size[1];
        let down = match cell.vertical {
            VerticalAlign::Middle => left / 2.0,
            VerticalAlign::Bottom => left,
            VerticalAlign::Top => 0.0,
            _ => baseline - rows::baseline(edges, &content),
        };
        let mut moved = Laid::default();
        moved.add(content, [0.0, down.max(0.0)]);
        let case = Case::with(
            *edges,
            &cell.look,
            Size { width: size[0], height: Some(size[1]) },
            Room { width: size[0], height: None },
        );
        let mut laid = self.enclose(&cell.look, None, &case, size[1], moved);
        if is_shared {
            collapse::unframe(&mut laid.fragments, &cell.look);
        }
        in_order(&mut laid.fragments);
        laid
    }
}

/// Where each of `sizes` starts, one after another, with `gap` between them and before the first.
fn starts(sizes: &[f32], gap: f32) -> Vec<f32> {
    let mut next = gap;
    sizes
        .iter()
        .map(|size| {
            let start = next;
            next += size + gap;
            start
        })
        .collect()
}

/// Where the lines before each column or row and after the last are, of a table whose cells touch.
fn lines(starts: &[f32], sizes: &[f32], is_reversed: bool) -> Vec<f32> {
    let mut ends = starts.iter().zip(sizes).map(|(start, size)| start + size);
    if is_reversed {
        ends.chain(starts.last().copied()).collect()
    } else {
        starts.iter().copied().chain(ends.next_back()).collect()
    }
}

/// How far the `sizes` in `range` reach, with `gap` between them.
fn span(sizes: &[f32], range: std::ops::Range<usize>, gap: f32) -> f32 {
    let count = range.len();
    sizes[range].iter().sum::<f32>() + gap * count.saturating_sub(1) as f32
}

/// The width `cell` is given: pixels from the outer edges of its frame, or a share of its table.
fn given(width: Option<Extent>, cell: &Cell, edges: f32) -> (Option<f32>, Option<f32>) {
    match width.and_then(Extent::length) {
        Some(length) if length.is_share() => (None, Some(length.fraction()).filter(|share| *share > 0.0)),
        Some(length) => (Some(outer(length.of(0.0), cell.look.sizing, edges)).filter(|width| *width > edges), None),
        None => (None, None),
    }
}
