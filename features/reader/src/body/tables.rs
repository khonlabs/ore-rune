//! Tables on their grid: each cell over the columns and rows it spans, the columns sharing the
//! table's width as the page sized them, and cells as far apart as the page set.

use ore_core::document::{Length, Placed, Table, VerticalAlign};
use rune::{El, GridTrack, col};

use super::boxes::room_inside;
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
        // A table keeps its cells' spacing round its edges as well as between them.
        let spacing = table.spacing.get();
        let columns = table.column_widths();
        // What its columns share where the page says how wide the table is: inside its frame,
        // but for the spacing round and between its cells.
        let shared = designed(look.width, setting.room)
            .map(|designed| (room_inside(look, designed) - spacing * (columns.len() + 1) as f32).max(0.0));
        let shares = shares(&columns, shared);
        let tracks: Vec<GridTrack> = shares.iter().map(|&share| GridTrack::new(0.0, share)).collect();
        let grid = self.dressed(col(), look, setting).grid_columns(&tracks).gap(spacing);
        let [top, right, bottom, left] = look.padding.to_array().map(|side| side.get() + spacing);
        let mut grid = grid.pt(top).pr(right).pb(bottom).pl(left);
        let inner = setting.within(look);
        for placed in table.placed() {
            let cell = placed.cell;
            let room = shared.map(|shared| room_inside(&cell.look, spanned(&placed, &shares, shared, spacing)));
            let setting = Setting { strong: cell.header, room, ..inner.within(&cell.look) };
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

/// How wide the page made a table of `width` in a column `room` points wide, as Ore draws it:
/// its width in points, kept to the column; a share of the column; or the column it fills. `None`
/// where neither says.
fn designed(width: Option<Length>, room: Option<f32>) -> Option<f32> {
    match width {
        Some(Length::Px(px)) => Some(room.map_or(px.get(), |room| room.min(px.get()))),
        Some(share) => room.map(|room| room * share.fraction().unwrap_or(1.0)),
        None => room,
    }
}

/// How wide `placed`'s columns are, side by side, when their `shares` of the grid share `shared`
/// points: the columns it spans and the `spacing` between them.
fn spanned(placed: &Placed<'_>, shares: &[f32], shared: f32, spacing: f32) -> f32 {
    let whole: f32 = shares.iter().sum();
    let columns = shares.get(placed.column..placed.column + placed.columns).unwrap_or_default();
    shared * columns.iter().sum::<f32>() / whole + spacing * placed.columns.saturating_sub(1) as f32
}

/// Each column's share of the `width` points a table's columns share, or of the room it is in:
/// a column the page set in points takes that many, one set as a percentage that share of the
/// table, and the columns it left unset share what is left equally. Without a width to share,
/// the table is as wide as its points and percentages together make it.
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
