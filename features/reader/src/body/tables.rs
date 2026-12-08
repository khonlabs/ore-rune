//! Tables on their grid: each cell over the columns and rows it spans, the columns sharing the
//! table's width as the page sized them, and cells as far apart as the page set.

use ore_core::document::{Length, Table, VerticalAlign};
use rune::{El, GridTrack, col};

use super::{Page, Setting, placed};
use crate::ReaderHost;

impl<H: ReaderHost> Page<'_, H> {
    /// `table` on its grid, placed across the column as its margins say.
    pub(super) fn table(&self, table: &Table, setting: Setting) -> El {
        let look = &table.look;
        let width = match look.width {
            Some(Length::Px(px)) => Some(px.get()),
            _ => None,
        };
        let tracks: Vec<GridTrack> =
            shares(&table.column_widths(), width).into_iter().map(|share| GridTrack::new(0.0, share)).collect();
        // A table keeps its cells' spacing round its edges as well as between them.
        let spacing = table.spacing.get();
        let grid = self.dressed(col(), look, setting).grid_columns(&tracks).gap(spacing);
        let [top, right, bottom, left] = look.padding.to_array().map(|side| side.get() + spacing);
        let mut grid = grid.pt(top).pr(right).pb(bottom).pl(left);
        let inner = setting.within(look);
        for placed in table.placed() {
            let cell = placed.cell;
            let setting = Setting { strong: cell.header, ..inner.within(&cell.look) };
            let element = self.dressed(col(), &cell.look, inner);
            let element = match cell.vertical {
                VerticalAlign::Top => element.justify_start(),
                VerticalAlign::Middle => element.justify_center(),
                VerticalAlign::Bottom => element.justify_end(),
            };
            let element = match cell.look.height {
                Some(height) => element.min_h(height.get()),
                None => element,
            };
            let element = self.stacked(element, &cell.blocks, setting).min_w(0.0);
            grid = grid.child(element.grid_place(placed.column, placed.columns, placed.row, placed.rows));
        }
        let grid = match (look.width, width) {
            (_, Some(width)) => grid.w_full().max_w(width),
            (Some(share), None) => grid.w_frac(share.fraction().unwrap_or(1.0)),
            (None, None) => grid.w_full(),
        };
        let narrow = look.width.is_some();
        placed(grid, look, setting, narrow)
    }
}

/// Each column's share of a table `width` points wide, or as wide as its room: a column the page
/// set in points takes that many, one set as a percentage that share of the table, and the
/// columns it left unset share what is left equally. Without a width of its own the table is
/// as wide as its points and percentages together make it.
pub(super) fn shares(columns: &[Option<Length>], width: Option<f32>) -> Vec<f32> {
    let points: f32 = columns
        .iter()
        .flatten()
        .filter_map(|column| match column {
            Length::Px(px) => Some(px.get()),
            Length::Percent(_) => None,
        })
        .sum();
    let percent: f32 = columns.iter().flatten().filter_map(|column| column.fraction()).sum();
    let unset = columns.iter().filter(|column| column.is_none()).count();
    // What the shares are in: the table's own width, else what its sized columns imply.
    let whole = match width {
        Some(width) => width,
        None if points > 0.0 && percent < 1.0 => points / (1.0 - percent),
        None => 100.0,
    };
    let left = (whole - points - percent * whole).max(0.0);
    let sized = columns.len() - unset;
    let rest = match (unset, left > 0.0) {
        (0, _) => 0.0,
        (n, true) => left / n as f32,
        // Nothing left over: an unset column takes what a sized one does on average.
        (_, false) if sized > 0 => (points + percent * whole) / sized as f32,
        (n, false) => whole / n as f32,
    };
    columns
        .iter()
        .map(|column| match column {
            Some(Length::Px(px)) => px.get(),
            Some(share @ Length::Percent(_)) => share.fraction().unwrap_or(0.0) * whole,
            None => rest,
        })
        .map(|share| share.max(f32::EPSILON))
        .collect()
}
