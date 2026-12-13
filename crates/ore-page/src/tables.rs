//! Tables on their grid, sized by the W3C CSS 2.1 §17.5.2.2 automatic table layout algorithm:
//! each column's `[min_content, max_content]` width is measured from its cells' shaped text,
//! pictures, boxes and nested tables, `<col>` and single-column cell widths are folded in,
//! multi-column (`colspan`) cells distribute any excess across the columns they span, and the
//! resolved tracks map onto Rune's `minmax(min, share fr)` grid tracks.

mod measure;

use ore_core::document::{Length, Look, Placed, Table, VerticalAlign};
use rune::{El, GridTrack, col};

use super::boxes::{Sizing, room_inside, taken_across};
use super::pictures::NARROWEST_LINE;
use super::{Page, Setting, placed};
use crate::Source;

/// Intrinsic and declared sizing of one table column (CSS 2.1 §17.5.2.2).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct ColSpec {
    /// Widest unbreakable run across cells in this column (outer cell width, points).
    pub min: f32,
    /// Widest unwrapped line across cells in this column (outer cell width, points, `>= min`).
    pub max: f32,
    /// Explicit pixel width declared on `<col>` or single-column cells, if any.
    pub px: Option<f32>,
    /// Explicit fractional share (`0.0..=1.0`) declared on `<col>` or cells, if any (`None` when
    /// `px` took precedence on the same column).
    pub percent: Option<f32>,
    /// Whether any cell in this column holds visible content.
    pub holds: bool,
}

impl<H: 'static, S: Source<H>> Page<'_, H, S> {
    /// `table` laid out on its grid and placed across its parent column as its margins or
    /// surrounding alignment ask.
    pub(super) fn table(&self, table: &Table, setting: Setting) -> El {
        let look = &table.look;
        let spacing = table.spacing.get();
        let inner = setting.within(look);
        let specs = solve_specs(self, table, inner, 0);
        let width = look.width.or_else(|| set_by_columns(&specs, look, spacing));
        let sizing = Sizing::of(&Look { width, ..*look }, false);
        let shared = sizing
            .width(setting.room)
            .map(|width| (room_inside(look, width) - spacing * (specs.len() + 1) as f32).max(0.0));
        let tracks = solve_tracks(&specs, sizing, shared);
        let is_content = matches!(sizing, Sizing::Content { .. });
        let rooms = if is_content { content_rooms(&specs) } else { track_rooms(&tracks, shared) };
        let grid_tracks: &[GridTrack] = if is_content { &[] } else { &tracks };
        let grid = self.dressed(col(), look, setting).grid_columns(grid_tracks).gap(spacing);
        let [top, right, bottom, left] = look.padding.to_array().map(|side| side.get() + spacing);
        let mut grid = grid.pt(top).pr(right).pb(bottom).pl(left);
        for placed_cell in table.placed() {
            let cell = placed_cell.cell;
            let across = spanned(&placed_cell, &rooms, spacing);
            let room = across.map(|across| room_inside(&cell.look, across));
            let cell_setting = Setting { room, ..inner.within(&cell.look) };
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
            let element = self.stacked(element, &cell.blocks, cell_setting).min_w(0.0);
            let element = match (is_content, across) {
                (true, Some(across)) => element.w(across),
                _ => element,
            };
            grid = grid.child(element.grid_place(
                placed_cell.column,
                placed_cell.columns,
                placed_cell.row,
                placed_cell.rows,
            ));
        }
        let grid = if is_content { grid.w_fit() } else { grid };
        placed(sizing.apply(grid), look, setting, true)
    }
}

/// Computes per-column [`ColSpec`]s for `table` following W3C CSS 2.1 §17.5.2.2 Steps 1–3.
pub(super) fn solve_specs<H: 'static, S: Source<H>>(
    page: &Page<'_, H, S>,
    table: &Table,
    setting: Setting,
    depth: usize,
) -> Vec<ColSpec> {
    let placed = table.placed();
    let count = placed.iter().map(|p| p.column + p.columns).max().unwrap_or(0);
    if count == 0 {
        return Vec::new();
    }
    let mut specs = vec![ColSpec::default(); count];
    for (col, spec) in specs.iter_mut().enumerate() {
        if let Some(Some(declared)) = table.col_widths.get(col) {
            apply_declared(spec, *declared);
        }
    }

    // Measure every placed cell once.
    let measured: Vec<[f32; 2]> = placed.iter().map(|p| page.cell_widths_at(p.cell, setting, depth)).collect();

    // Pass 1: single-column cells (`colspan == 1`).
    for (p, &[c_min, c_max]) in placed.iter().zip(&measured) {
        if p.columns != 1 {
            continue;
        }
        let spec = &mut specs[p.column];
        spec.holds |= c_max > 0.0 || p.cell.look.paints();
        spec.min = spec.min.max(c_min);
        spec.max = spec.max.max(c_max).max(spec.min);
        if let Some(declared) = p.cell.look.width {
            apply_declared(spec, declared);
        }
    }

    // Pass 2: multi-column (`colspan > 1`) cells distribute any excess `min`, `max` or `%` width
    // across the columns they span.
    let spacing = table.spacing.get();
    for (p, &[c_min, c_max]) in placed.iter().zip(&measured) {
        if p.columns <= 1 {
            continue;
        }
        let range = p.column..p.column + p.columns;
        let gaps = spacing * (p.columns - 1) as f32;

        // Minimum content distribution.
        let need_min = (c_min - gaps).max(0.0);
        let cur_min: f32 = specs[range.clone()].iter().map(|s| s.min).sum();
        if need_min > cur_min {
            distribute_width(&mut specs[range.clone()], need_min - cur_min, true);
        }

        // Preferred / explicit pixel width distribution.
        let asked_px = match p.cell.look.width {
            Some(Length::Px(px)) => px.get(),
            _ => 0.0,
        };
        let need_max = (c_max.max(asked_px) - gaps).max(0.0);
        let cur_max: f32 = specs[range.clone()].iter().map(|s| s.px.map_or(s.max, |px| px.max(s.min))).sum();
        if need_max > cur_max {
            distribute_width(&mut specs[range.clone()], need_max - cur_max, false);
        }

        // Percentage distribution across unsized spanned columns.
        if let Some(share) = p.cell.look.width.and_then(Length::fraction).filter(|&f| f > 0.0) {
            let cur_pct: f32 = specs[range.clone()].iter().filter_map(|s| s.percent).sum();
            if share > cur_pct {
                distribute_percent(&mut specs[range], share - cur_pct);
            }
        }
    }

    specs
}

fn apply_declared(spec: &mut ColSpec, declared: Length) {
    match declared {
        Length::Px(px) => {
            let w = px.get();
            spec.px = Some(spec.px.map_or(w, |had| had.max(w)));
            spec.percent = None;
            spec.max = spec.max.max(w);
        }
        Length::Percent(_) => {
            if spec.px.is_none()
                && let Some(f) = declared.fraction().filter(|&f| f > 0.0)
            {
                spec.percent = Some(spec.percent.map_or(f, |had| had.max(f)));
            }
        }
    }
}

/// Distributes `extra` points across `slice`: preferring unconstrained content columns first, then
/// non-pixel columns, then all columns equally.
fn distribute_width(slice: &mut [ColSpec], extra: f32, is_min: bool) {
    if slice.is_empty() || extra <= 0.0 {
        return;
    }
    let content_count = slice.iter().filter(|s| s.px.is_none() && s.percent.is_none() && s.holds).count();
    let non_px_count = slice.iter().filter(|s| s.px.is_none()).count();
    let mode = if content_count > 0 {
        0
    } else if non_px_count > 0 {
        1
    } else {
        2
    };
    let eligible = |s: &ColSpec| match mode {
        0 => s.px.is_none() && s.percent.is_none() && s.holds,
        1 => s.px.is_none(),
        _ => true,
    };
    let count = match mode {
        0 => content_count,
        1 => non_px_count,
        _ => slice.len(),
    } as f32;
    let add = extra / count;
    for spec in slice.iter_mut().filter(|s| eligible(s)) {
        if is_min {
            spec.min += add;
            spec.max = spec.max.max(spec.min);
        } else {
            spec.max += add;
            if let Some(px) = &mut spec.px {
                *px += add;
            }
        }
    }
}

fn distribute_percent(slice: &mut [ColSpec], extra: f32) {
    let content_unsized = slice.iter().filter(|s| s.px.is_none() && s.percent.is_none() && s.holds).count();
    let any_unsized = slice.iter().filter(|s| s.px.is_none() && s.percent.is_none()).count();
    if any_unsized == 0 {
        return;
    }
    let only_holds = content_unsized > 0;
    let count = (if only_holds { content_unsized } else { any_unsized }) as f32;
    let add = extra / count;
    for spec in slice.iter_mut() {
        if spec.px.is_none() && spec.percent.is_none() && (!only_holds || spec.holds) {
            spec.percent = Some(add);
        }
    }
}

/// Converts resolved column [`ColSpec`]s into Taffy [`GridTrack`]s (`minmax(min, share fr)`).
pub(super) fn solve_tracks(specs: &[ColSpec], sizing: Sizing, shared: Option<f32>) -> Vec<GridTrack> {
    if specs.is_empty() {
        return Vec::new();
    }
    // Cap the sum of column `min` floors so narrow viewports (`NARROWEST_LINE`) never overflow past
    // the reader body when a table has many or wide unbreakable words.
    let limit = shared.map_or(NARROWEST_LINE, |r| r.min(NARROWEST_LINE));
    let total_min: f32 = specs.iter().map(|s| s.min).sum();
    let min_scale = if total_min > limit && total_min > 0.0 { limit / total_min } else { 1.0 };
    let floor = |s: &ColSpec| s.min * min_scale;

    if matches!(sizing, Sizing::Content { .. }) {
        return specs
            .iter()
            .map(|s| {
                let min_c = floor(s);
                if let Some(px) = s.px {
                    GridTrack::fixed(px.max(min_c))
                } else if s.holds || s.max > 0.0 {
                    GridTrack::new(min_c, s.max.max(min_c).max(1.0))
                } else {
                    GridTrack::fixed(0.0)
                }
            })
            .collect();
    }

    let held_auto = specs.iter().filter(|s| s.px.is_none() && s.percent.is_none() && s.holds).count();
    let takes_rest = |s: &ColSpec| s.px.is_none() && s.percent.is_none() && (s.holds || held_auto == 0);
    let takers = specs.iter().filter(|s| takes_rest(s)).count();
    let sized = specs.iter().filter(|s| s.px.is_some() || s.percent.is_some()).count();
    let set_px: f32 = specs.iter().filter_map(|s| s.px.map(|px| px.max(s.min))).sum();
    let total_pct: f32 = specs.iter().filter_map(|s| s.percent).sum();
    let flex = |min_c: f32, share: f32| GridTrack::new(min_c, share.max(f32::EPSILON));

    // Greedy percentage columns (`<td width="100%">` or percentages summing to `>= 100%`):
    // non-percent columns shrink-wrap to their floor (or fixed pixel width) while percentage
    // columns share the remaining room proportionally.
    if takers > 0 && total_pct >= 1.0 {
        let overflow_px = shared.is_some_and(|w| set_px > w);
        return specs
            .iter()
            .map(|s| {
                let min_c = floor(s);
                if let Some(px) = s.px {
                    if overflow_px { flex(min_c, px.max(s.min)) } else { GridTrack::fixed(px.max(min_c)) }
                } else if let Some(pct) = s.percent {
                    flex(min_c, pct * 100.0)
                } else if s.holds {
                    GridTrack::fixed(min_c)
                } else {
                    GridTrack::fixed(0.0)
                }
            })
            .collect();
    }

    let weight = |s: &ColSpec| {
        if held_auto > 0 { s.max.max(s.min).max(1.0) } else { 1.0 }
    };
    let weight_sum: f32 = specs.iter().filter(|s| takes_rest(s)).map(weight).sum::<f32>().max(f32::EPSILON);

    let whole = match takers {
        0 if set_px > 0.0 && total_pct < 1.0 => Some(set_px / (1.0 - total_pct)),
        0 => Some(100.0),
        _ => shared,
    };

    match whole {
        Some(whole) => {
            let taken = set_px + total_pct * whole;
            let rest = if whole > taken { whole - taken } else { takers as f32 * taken / sized.max(1) as f32 };
            specs
                .iter()
                .map(|s| {
                    let min_c = floor(s);
                    if let Some(px) = s.px {
                        flex(min_c, px.max(s.min))
                    } else if let Some(pct) = s.percent {
                        flex(min_c, pct * whole)
                    } else if takes_rest(s) {
                        flex(min_c, rest * weight(s) / weight_sum)
                    } else {
                        GridTrack::fixed(0.0)
                    }
                })
                .collect()
        }
        None => {
            let rest = (100.0 * (1.0 - total_pct)).max(0.0);
            specs
                .iter()
                .map(|s| {
                    let min_c = floor(s);
                    if let Some(px) = s.px {
                        GridTrack::fixed(px.max(min_c))
                    } else if let Some(pct) = s.percent {
                        flex(min_c, pct * 100.0)
                    } else if takes_rest(s) {
                        flex(min_c, rest * weight(s) / weight_sum)
                    } else {
                        GridTrack::fixed(0.0)
                    }
                })
                .collect()
        }
    }
}

fn content_rooms(specs: &[ColSpec]) -> Vec<Option<f32>> {
    specs.iter().map(|s| s.px.map(|px| px.max(s.min))).collect()
}

/// Known column widths in points when `shared` points are available across the columns.
fn track_rooms(tracks: &[GridTrack], shared: Option<f32>) -> Vec<Option<f32>> {
    let fixed: f32 = tracks.iter().filter(|t| t.share == 0.0).map(|t| t.min).sum();
    let shares: f32 = tracks.iter().map(|t| t.share).sum();
    let left = shared.map(|shared| (shared - fixed).max(0.0));
    tracks
        .iter()
        .map(|track| match track.share > 0.0 {
            true => left.map(|left| (left * track.share / shares).max(track.min)),
            false => Some(track.min),
        })
        .collect()
}

/// Implicit table width from column specs when the `<table>` element itself declared no width:
/// `100%` when any column asks for a percentage share, or the sum of pixel columns when every
/// column declared an explicit pixel width.
fn set_by_columns(specs: &[ColSpec], look: &Look, spacing: f32) -> Option<Length> {
    if specs.is_empty() {
        return None;
    }
    if specs.iter().any(|s| s.percent.is_some()) {
        return Some(Length::percent(100.0));
    }
    if specs.iter().all(|s| s.px.is_some()) {
        let cols: f32 = specs.iter().map(|s| s.px.unwrap_or(0.0).max(s.min)).sum();
        return Some(Length::px(cols + spacing * (specs.len() + 1) as f32 + taken_across(look)));
    }
    None
}

fn spanned(placed: &Placed<'_>, rooms: &[Option<f32>], spacing: f32) -> Option<f32> {
    let columns = rooms.get(placed.column..placed.column + placed.columns)?;
    let across: f32 = columns.iter().copied().sum::<Option<f32>>()?;
    Some(across + spacing * placed.columns.saturating_sub(1) as f32)
}

#[cfg(test)]
mod tests;
