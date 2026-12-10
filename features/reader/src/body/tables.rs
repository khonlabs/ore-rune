//! Tables on their grid: each cell over the columns and rows it spans, cells as far apart as the
//! page set, and the table and its columns as wide as the page's widths make them, as on the
//! web: a width the page set is kept, and one it left unset is as wide as what it holds.
//!
//! Nothing here works out how wide content is. A width the page left unset is left to the layout
//! engine, which is what sets the content: a table without a width fits what it holds, and
//! columns without widths are tracks the grid adds as wide as their cells need.

use ore_core::document::{ColumnWidth, Length, Look, Placed, Table, VerticalAlign};
use rune::{El, GridTrack, col};

use super::boxes::{Sizing, room_inside, taken_across};
use super::{Page, Setting, placed};
use crate::ReaderHost;

impl<H: ReaderHost> Page<'_, H> {
    /// `table` on its grid, placed across the column as its margins say, else where the boxes
    /// around it are aligned.
    pub(super) fn table(&self, table: &Table, setting: Setting) -> El {
        let look = &table.look;
        // A table keeps its cells' spacing round its edges as well as between them.
        let spacing = table.spacing.get();
        let widths = table.column_widths();
        let width = look.width.or_else(|| set_by_columns(&widths, look, spacing));
        let sizing = Sizing::of(&Look { width, ..*look }, false);
        // What the columns share of the table, where the page's widths say how wide it is: what
        // is inside its frame, but for the spacing round and between its cells.
        let shared = sizing
            .width(setting.room)
            .map(|width| (room_inside(look, width) - spacing * (widths.len() + 1) as f32).max(0.0));
        let columns = match sizing {
            Sizing::Content { .. } => Columns::content(&widths),
            Sizing::Fill { .. } | Sizing::Share { .. } => Columns::of(&widths, shared),
        };
        let rooms = columns.rooms(shared);
        let grid = self.dressed(col(), look, setting).grid_columns(columns.tracks()).gap(spacing);
        let [top, right, bottom, left] = look.padding.to_array().map(|side| side.get() + spacing);
        let mut grid = grid.pt(top).pr(right).pb(bottom).pl(left);
        let inner = setting.within(look);
        for placed in table.placed() {
            let cell = placed.cell;
            let across = spanned(&placed, &rooms, spacing);
            let room = across.map(|across| room_inside(&cell.look, across));
            let setting = Setting { room, ..inner.within(&cell.look) };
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
            let element = match (&columns, across) {
                // No track keeps these columns to their points: their cells do.
                (Columns::Content(_), Some(across)) => element.w(across),
                _ => element,
            };
            grid = grid.child(element.grid_place(placed.column, placed.columns, placed.row, placed.rows));
        }
        let grid = match sizing {
            // A column stretches what is in it across: a table as wide as what it holds isn't.
            Sizing::Content { .. } => grid.w_fit(),
            Sizing::Fill { .. } | Sizing::Share { .. } => grid,
        };
        placed(sizing.apply(grid), look, setting, true)
    }
}

/// How a table's columns come by their widths.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Columns {
    /// From the page's widths: each column's track on the grid, a width in points or a share of
    /// what those leave of the table.
    Tracks(Vec<GridTrack>),
    /// From what they hold: each column as wide as its cells need, the columns sharing the table
    /// equally where they need more than it has, and what is left over where they need less.
    /// Per column, the points the page set it in, which its cells keep.
    Content(Vec<Option<f32>>),
}

impl Columns {
    /// The columns of a table as wide as its page set it, which sized them as `widths` say; they
    /// share `shared` points where the page's widths say how many that is.
    ///
    /// A column the page left unset takes what the sized ones leave: the one that holds
    /// something, else those it left empty, between them. Of a width that is known, every column
    /// is a share, so they give way together in a narrower reader; of one that isn't, a column in
    /// points is that many points, and the table as wide as its shares must be to hold what they
    /// do, as on the web: a column half of it makes it twice as wide as what the column holds.
    /// With every column sized, they share the table in proportion, a percentage being that share
    /// of it. Several unset columns that hold something are as wide as that
    /// ([`Columns::content`]), no width of the page's saying what each has of the room.
    pub(super) fn of(widths: &[ColumnWidth], shared: Option<f32>) -> Self {
        let held = widths.iter().filter(|width| **width == ColumnWidth::Content).count();
        if held > 1 {
            return Self::content(widths);
        }
        let takes_rest = |width: &ColumnWidth| match width {
            ColumnWidth::Set(_) => false,
            ColumnWidth::Content => true,
            ColumnWidth::Empty => held == 0,
        };
        let takers = widths.iter().filter(|width| takes_rest(width)).count();
        let sized = widths.iter().filter(|width| matches!(width, ColumnWidth::Set(_))).count();
        let set: f32 = widths.iter().filter_map(points).sum();
        let percent: f32 = widths.iter().filter_map(fraction).sum();
        // What the shares are in: with every column sized, the width their points and
        // percentages make together; else the table's own, where the page's widths say.
        let whole = match takers {
            0 if set > 0.0 && percent < 1.0 => Some(set / (1.0 - percent)),
            0 => Some(100.0),
            _ => shared,
        };
        let share = |share: f32| GridTrack::new(0.0, share.max(f32::EPSILON));
        // A column's track when one in points is `points` wide, a percentage is of `whole`, and
        // the columns that take the rest have `rest` between them.
        let track = |width: &ColumnWidth, points: &dyn Fn(f32) -> GridTrack, whole: f32, rest: f32| match width {
            ColumnWidth::Set(Length::Px(px)) => points(px.get()),
            ColumnWidth::Set(width) => share(width.fraction().unwrap_or(0.0) * whole),
            width if takes_rest(width) => share(rest / takers as f32),
            // Nothing in it, beside a column that holds something: no room is its own.
            _ => GridTrack::fixed(0.0),
        };
        let tracks = match whole {
            Some(whole) => {
                let taken = set + percent * whole;
                // Columns that ask for all there is or more: an unset one takes what a sized one
                // does on average.
                let rest = if whole > taken { whole - taken } else { takers as f32 * taken / sized.max(1) as f32 };
                widths.iter().map(|width| track(width, &share, whole, rest)).collect()
            }
            // Shares in percent of the table, as its page wrote them. Nothing says how wide the
            // table is, so the layout makes it as wide as each share must be to hold what it
            // does, as the web does; a share under one, which a fraction of the table would be,
            // holds only that fraction of it (CSS `fr`).
            None => {
                widths.iter().map(|width| track(width, &GridTrack::fixed, 100.0, 100.0 * (1.0 - percent))).collect()
            }
        };
        Self::Tracks(tracks)
    }

    /// The columns of a table as wide as what it holds, or of one where several columns the page
    /// left unset hold something: each as wide as what it holds, but one the page set in points,
    /// which is that wide.
    pub(super) fn content(widths: &[ColumnWidth]) -> Self {
        Self::Content(widths.iter().map(points).collect())
    }

    /// The tracks the page's widths set; none where its columns are as wide as what they hold,
    /// which the grid adds for the cells placed on it.
    fn tracks(&self) -> &[GridTrack] {
        match self {
            Self::Tracks(tracks) => tracks,
            Self::Content(_) => &[],
        }
    }

    /// How wide the page made each column, in its points, when the columns share `shared` of
    /// them: `None` where its widths don't say, the column being as wide as what it holds or a
    /// share of a width unknown.
    fn rooms(&self, shared: Option<f32>) -> Vec<Option<f32>> {
        match self {
            Self::Content(points) => points.clone(),
            Self::Tracks(tracks) => {
                let fixed: f32 = tracks.iter().filter(|track| track.share == 0.0).map(|track| track.min).sum();
                let shares: f32 = tracks.iter().map(|track| track.share).sum();
                let left = shared.map(|shared| (shared - fixed).max(0.0));
                tracks
                    .iter()
                    .map(|track| match track.share > 0.0 {
                        true => left.map(|left| left * track.share / shares),
                        false => Some(track.min),
                    })
                    .collect()
            }
        }
    }
}

/// A column's width in points, where the page set it so.
fn points(width: &ColumnWidth) -> Option<f32> {
    match width {
        ColumnWidth::Set(Length::Px(px)) => Some(px.get()),
        _ => None,
    }
}

/// A column's share of its table, where the page set it so.
fn fraction(width: &ColumnWidth) -> Option<f32> {
    match width {
        ColumnWidth::Set(width) => width.fraction(),
        _ => None,
    }
}

/// The width a table of `look` has from its columns, `spacing` apart, when its page set none on
/// the table itself, as on the web: with each column in points, as wide as they are together;
/// with one a share of the table, all of the column the table is in, a share wanting the table
/// wide enough to hold what the column does. `None` where they don't say, the table being as
/// wide as what it holds.
fn set_by_columns(widths: &[ColumnWidth], look: &Look, spacing: f32) -> Option<Length> {
    if widths.iter().any(|width| fraction(width).is_some()) {
        return Some(Length::percent(100.0));
    }
    let columns: f32 = widths.iter().map(points).sum::<Option<f32>>().filter(|_| !widths.is_empty())?;
    Some(Length::px(columns + spacing * (widths.len() + 1) as f32 + taken_across(look)))
}

/// How wide the columns `placed` is over are together, the `spacing` between them with them,
/// when each is as wide as `rooms` says: `None` where one of them doesn't say.
fn spanned(placed: &Placed<'_>, rooms: &[Option<f32>], spacing: f32) -> Option<f32> {
    let columns = rooms.get(placed.column..placed.column + placed.columns)?;
    let across: f32 = columns.iter().copied().sum::<Option<f32>>()?;
    Some(across + spacing * placed.columns.saturating_sub(1) as f32)
}
