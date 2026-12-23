//! How wide a table's columns are: what each asks for, from its cells and those that span it, and
//! its part of the table's room.

use crate::engine::Engine;
use crate::wide::{Wide, known};

use super::{Placed, Sheet, given};

/// Wider than any page: what a table asks for whose other columns leave none of it to one.
pub(super) const ENDLESS: f32 = 100_000.0;

/// What a column asks for.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Column {
    pub least: f32,
    pub most: f32,
    /// Its share of the table, where it is given one.
    pub share: Option<f32>,
    /// Whether it is given a width.
    pub is_set: bool,
}

impl Column {
    /// Takes in what a cell in it alone, `wide`, asks.
    fn take(&mut self, wide: Wide, is_set: bool, share: Option<f32>) {
        self.least = self.least.max(wide.least);
        self.most = match (self.is_set, is_set) {
            (true, false) => self.most.max(wide.least),
            (false, true) => wide.most.max(self.least),
            _ => self.most.max(wide.most),
        };
        self.is_set |= is_set;
        self.share = match (self.share, share) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        };
        self.most = self.most.max(self.least);
    }
}

impl<'d> Engine<'d, '_> {
    /// What each column of `sheet` asks for.
    pub(super) fn columns(&self, sheet: &Sheet<'d>) -> Vec<Column> {
        let mut columns = vec![Column::default(); sheet.columns];
        for (column, width) in columns.iter_mut().zip(&sheet.table.columns) {
            let Some(width) = width else { continue };
            match known(Some(*width)) {
                Some(width) if width > 0.0 => (column.most, column.is_set) = (width, true),
                Some(_) => {}
                None => column.share = Some(width.fraction()).filter(|share| *share > 0.0),
            }
        }
        let is_fixed = sheet.is_fixed();
        let counted = |placed: &&Placed<'d>| !is_fixed || placed.row == 0;
        let mut cells: Vec<&Placed<'d>> = sheet.cells.iter().filter(counted).collect();
        cells.sort_by_key(|placed| placed.columns);
        for placed in cells {
            let look = &placed.cell.look;
            let edges = placed.bare;
            let (width, share) = given(look.width, placed.cell, edges);
            let range = placed.column..placed.column + placed.columns;
            let gaps = sheet.spacing[0] * (placed.columns - 1) as f32;
            if is_fixed {
                // Its first row says how wide its columns are, where nothing before did.
                let count = placed.columns as f32;
                for column in &mut columns[range] {
                    if !column.is_set && column.share.is_none() {
                        column.share = share.map(|share| share / count);
                        if let Some(width) = width {
                            column.most = (width - gaps).max(0.0) / count;
                            column.is_set = true;
                        }
                    }
                }
                continue;
            }
            let mut wide = self.cell_asks(placed);
            let bound = |length| known(length).map(|length| crate::boxes::outer(length, look.sizing, edges));
            if let Some(least) = bound(look.min_width).filter(|_| !self.gives) {
                wide.least = wide.least.max(least);
            }
            wide.most = width.unwrap_or(wide.most).max(wide.least);
            if let Some(most) = bound(look.max_width) {
                wide.most = wide.most.min(most).max(wide.least);
            }
            if placed.columns == 1 {
                columns[placed.column].take(wide, width.is_some(), share);
            } else {
                let wide = wide.plus(-gaps);
                spread(&mut columns[range], wide, share);
            }
        }
        // Shares past the whole table are cut, the last columns' first.
        let mut left = 1.0;
        for column in &mut columns {
            if let Some(share) = &mut column.share {
                *share = share.min(left);
                left -= *share;
            }
        }
        columns
    }
}

/// Makes `columns` hold a cell over all of them that asks for `wide`.
fn spread(columns: &mut [Column], wide: Wide, share: Option<f32>) {
    let taken: f32 = columns.iter().filter_map(|column| column.share).sum();
    if let Some(over) = share.map(|share| share - taken).filter(|over| *over > 0.0) {
        // What it asks past its columns' own shares goes to those with none, by what is in them.
        let free = columns.iter().filter(|column| column.share.is_none()).count() as f32;
        let most: f32 = columns.iter().filter(|column| column.share.is_none()).map(|column| column.most).sum();
        for column in columns.iter_mut().filter(|column| column.share.is_none()) {
            let part = if most > 0.0 { column.most / most } else { 1.0 / free };
            column.share = Some(over * part).filter(|share| *share > 0.0);
        }
    }
    let least = part(columns, wide.least);
    for (column, least) in columns.iter_mut().zip(least) {
        column.least = column.least.max(least);
        column.most = column.most.max(column.least);
    }
    let most = part(columns, wide.most);
    for (column, most) in columns.iter_mut().zip(most) {
        column.most = column.most.max(most);
    }
}

/// How wide a table of `columns` asks to be, but for the room around and between them.
pub(super) fn asks(columns: &[Column]) -> Wide {
    let least: f32 = columns.iter().map(|column| column.least).sum();
    let most: f32 = columns.iter().map(|column| column.most).sum();
    let shares: f32 = columns.iter().filter_map(|column| column.share).sum();
    let others: f32 = columns.iter().filter(|column| column.share.is_none()).map(|column| column.most).sum();
    // As wide as the whole its columns' shares are of.
    let whole = columns.iter().filter_map(|column| Some(column.most / column.share.filter(|share| *share > 0.0)?));
    let whole = whole.fold(0.0, f32::max);
    let left = 1.0 - shares;
    let rest = match left > 0.0001 {
        _ if others <= 0.0 || shares <= 0.0 => 0.0,
        true => others / left,
        false => ENDLESS,
    };
    Wide { least, most: most.max(whole).max(rest).min(ENDLESS).max(least) }
}

/// How wide each of `columns` is in a table that leaves them `room`.
pub(super) fn share(columns: &[Column], room: f32, is_fixed: bool) -> Vec<f32> {
    if is_fixed { fixed(columns, room) } else { part(columns, room) }
}

/// Columns as wide as they are given, the rest sharing what is left alike.
fn fixed(columns: &[Column], room: f32) -> Vec<f32> {
    let own = |column: &Column| match column.share {
        Some(share) => Some(share * room),
        None => column.is_set.then_some(column.most),
    };
    let taken: f32 = columns.iter().filter_map(own).sum();
    let free = columns.iter().filter(|column| own(column).is_none()).count();
    let left = (room - taken).max(0.0);
    let scale = if free == 0 && taken > 0.0 && taken < room { room / taken } else { 1.0 };
    columns.iter().map(|column| own(column).map_or_else(|| left / free as f32, |width| width * scale)).collect()
}

/// `room` shared between `columns` (CSS Tables 3 §3.9.3.1): each gets the least it asks for, then
/// those with a share of the table that, then those given a width that, then the rest what is in
/// them, each step as far as the room goes; what is left past that goes to the columns that ask for
/// no width, or else to those that do.
fn part(columns: &[Column], room: f32) -> Vec<f32> {
    let shared = |column: &Column| column.share.map(|share| (share * room).max(column.least));
    let least: Vec<f32> = columns.iter().map(|column| column.least).collect();
    let by_share: Vec<f32> = columns.iter().map(|column| shared(column).unwrap_or(column.least)).collect();
    let by_width: Vec<f32> = columns
        .iter()
        .map(|column| shared(column).unwrap_or(if column.is_set { column.most } else { column.least }))
        .collect();
    let by_words: Vec<f32> = columns.iter().map(|column| shared(column).unwrap_or(column.most)).collect();
    let guesses = [least, by_share, by_width, by_words];
    let total = |widths: &[f32]| widths.iter().sum::<f32>();
    if room <= total(&guesses[0]) {
        return guesses[0].clone();
    }
    for pair in guesses.windows(2) {
        let [from, to] = [total(&pair[0]), total(&pair[1])];
        if room <= to {
            let part = if to > from { (room - from) / (to - from) } else { 0.0 };
            return pair[0].iter().zip(&pair[1]).map(|(from, to)| from + (to - from) * part).collect();
        }
    }
    let widest = &guesses[3];
    let over = room - total(widest);
    let is_free = |column: &Column| column.share.is_none() && !column.is_set;
    let weigh = |weight: &dyn Fn(&Column) -> f32| -> Option<Vec<f32>> {
        let weights: Vec<f32> = columns.iter().map(weight).collect();
        let sum: f32 = weights.iter().sum();
        (sum > 0.0).then(|| widest.iter().zip(weights).map(|(width, weight)| width + over * weight / sum).collect())
    };
    weigh(&|column| if is_free(column) { column.most } else { 0.0 })
        .or_else(|| weigh(&|column| f32::from(u8::from(is_free(column)))))
        .or_else(|| weigh(&|column| if column.share.is_none() { column.most } else { 0.0 }))
        .or_else(|| weigh(&|column| column.share.unwrap_or(0.0)))
        .or_else(|| weigh(&|_| 1.0))
        .unwrap_or_else(|| widest.clone())
}
