//! How tall a table's rows are: as tall as their cells, those that span several sharing what they
//! lack between them, and the table's own height shared by all.

use ore_core::document::VerticalAlign;

use crate::along::span;
use crate::boxes::{Case, Edges, outer};
use crate::engine::{Laid, NEAR};

use super::Sheet;

/// How tall a row is.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Row {
    pub height: f32,
    /// How far down it the first lines of the cells that stand by those are.
    pub baseline: f32,
    /// Whether a cell of it is given a height.
    is_set: bool,
    /// Its share of the table's height, where a cell of it is given one.
    share: Option<f32>,
    /// Whether any cell starts in it.
    holds: bool,
}

/// The rows of `sheet`, whose cells hold `contents`, in the table's box `case`.
pub(super) fn rows(sheet: &Sheet<'_>, contents: &[(Laid<'_>, f32)], case: &Case) -> Vec<Row> {
    let mut rows = vec![Row::default(); sheet.rows];
    let gap = sheet.spacing[1];
    // How tall each cell is, and how much of it is under its first line.
    let tall = |n: usize| {
        let placed = &sheet.cells[n];
        let look = &placed.cell.look;
        let edges = placed.edges.down();
        let set = look.height.and_then(|height| height.fixed()).map(|height| outer(height, look.sizing, edges));
        let least = look.min_height.and_then(|height| height.fixed()).map(|height| outer(height, look.sizing, edges));
        (contents[n].0.size[1] + edges).max(set.unwrap_or(0.0)).max(least.unwrap_or(0.0))
    };
    let mut spanning = Vec::new();
    // Of the cells of a row that stand by their first lines, how far under it the lowest reaches.
    let mut under = vec![0.0_f32; sheet.rows];
    for (n, placed) in sheet.cells.iter().enumerate() {
        let row = &mut rows[placed.row];
        row.holds = true;
        let look = &placed.cell.look;
        let height = tall(n);
        let by_line =
            !matches!(placed.cell.vertical, VerticalAlign::Top | VerticalAlign::Middle | VerticalAlign::Bottom);
        if by_line {
            let baseline = baseline(&placed.edges, &contents[n].0);
            row.baseline = row.baseline.max(baseline);
            if placed.rows == 1 {
                under[placed.row] = under[placed.row].max(height - baseline);
            }
        }
        if placed.rows > 1 {
            spanning.push((n, height));
            continue;
        }
        row.height = row.height.max(height);
        match look.height {
            Some(height) if height.is_share() => {
                row.share = Some(row.share.unwrap_or(0.0).max(height.fraction()));
            }
            Some(_) => row.is_set = true,
            None => {}
        }
    }
    for (row, under) in rows.iter_mut().zip(under) {
        row.height = row.height.max(row.baseline + under);
    }
    spanning.sort_by_key(|(n, _)| sheet.cells[*n].rows);
    for (n, height) in spanning {
        let placed = &sheet.cells[n];
        let range = placed.row..placed.row + placed.rows;
        let heights: Vec<f32> = rows[range.clone()].iter().map(|row| row.height).collect();
        let lacks = height - span(&heights, 0..heights.len(), gap);
        if lacks > 0.0 {
            grow(&mut rows[range], lacks);
        }
    }
    let taken = case.edges.down() + gap * if rows.is_empty() { 0.0 } else { rows.len() as f32 + 1.0 };
    let whole = (case.least_inside() + case.edges.down() - taken).max(0.0);
    let height: f32 = rows.iter().map(|row| row.height).sum();
    if whole > height + NEAR {
        fill(&mut rows, whole);
    }
    rows
}

/// How far down a cell of `edges` that holds `content` its first line is: at the end of what is in it
/// where it has none.
pub(super) fn baseline(edges: &Edges, content: &Laid<'_>) -> f32 {
    edges.top() + content.first.unwrap_or(content.size[1])
}

/// Makes `rows` taller by `lacks` for a cell over all of them.
fn grow(rows: &mut [Row], lacks: f32) {
    // Rows given no height grow first, by how tall they are; empty ones only where all are.
    let by = |weight: &dyn Fn(&Row) -> f32, rows: &mut [Row]| {
        let sum: f32 = rows.iter().map(weight).sum();
        if sum <= 0.0 {
            return false;
        }
        rows.iter_mut().for_each(|row| row.height += lacks * weight(row) / sum);
        true
    };
    let is_free = |row: &Row| !row.is_set && row.share.is_none();
    if by(&|row| if is_free(row) { row.height } else { 0.0 }, rows) {
        return;
    }
    if rows.iter().any(is_free) {
        // The last of those with nothing in them takes it.
        if let Some(row) = rows.iter_mut().rev().find(|row| !row.is_set && row.share.is_none()) {
            row.height += lacks;
        }
        return;
    }
    if !by(&|row| row.height, rows) {
        by(&|_| 1.0, rows);
    }
}

/// Makes `rows` fill a table `whole` tall.
fn fill(rows: &mut [Row], whole: f32) {
    // Those given a share of it get that first.
    let mut left = whole - rows.iter().map(|row| row.height).sum::<f32>();
    for row in rows.iter_mut() {
        if let Some(share) = row.share {
            let more = (share.min(1.0) * whole - row.height).clamp(0.0, left);
            row.height += more;
            left -= more;
        }
    }
    if left <= NEAR {
        return;
    }
    let by = |weight: &dyn Fn(&Row) -> f32, rows: &mut [Row]| {
        let sum: f32 = rows.iter().map(weight).sum();
        if sum > 0.0 {
            rows.iter_mut().for_each(|row| row.height += left * weight(row) / sum);
        }
        sum > 0.0
    };
    let is_free = |row: &Row| !row.is_set && row.share.is_none();
    let _ = by(&|row| if is_free(row) { row.height } else { 0.0 }, rows)
        || by(&|row| f32::from(u8::from(is_free(row))), rows)
        || by(&|row| row.height, rows)
        || by(&|_| 1.0, rows);
}
