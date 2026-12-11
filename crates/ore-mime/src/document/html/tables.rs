//! Reading an HTML or CSS table (`<table>`, `<thead>`, `<tbody>`, `<tfoot>`, `<colgroup>`, `<col>`,
//! `<tr>`, `<td>`, `<th>`, `<caption>` and `display: table-*`) into a [`Table`].
//!
//! Row-groups, column-groups and rows are phases of the table itself rather than block boxes above
//! it, so a style on `<thead>`, `<tbody>` or `<tr>` never wraps its rows out of the table, and a
//! closed cell's alignment never leaks onto the row or row-group that follows it.

use std::collections::HashMap;

use ore_core::document::{
    Alignment, Block, Border, Cell, Color, Length, Look, MAX_SPAN, Px, Sides, Table, VerticalAlign,
};

use super::super::css::{self, Declared, Display};
use super::super::tree::Tag;
use super::style::GRAY;

/// Which section of a table a row-group represents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum GroupKind {
    Head,
    Body,
    /// Kept apart while reading and placed after all body rows when the table closes, as HTML
    /// orders `<tfoot>` wherever it was written.
    Foot,
}

impl GroupKind {
    pub fn of(name: &str, display: Display) -> Option<Self> {
        match display {
            Display::HeaderGroup => Some(Self::Head),
            Display::RowGroup => Some(Self::Body),
            Display::FooterGroup => Some(Self::Foot),
            _ => match name {
                "thead" => Some(Self::Head),
                "tbody" => Some(Self::Body),
                "tfoot" => Some(Self::Foot),
                _ => None,
            },
        }
    }
}

/// What a table's attributes (`cellpadding`, `border`) give each cell until its own styles say
/// otherwise.
#[derive(Clone, Copy, Debug, Default)]
struct CellDefaults {
    padding: Px,
    border: Option<Border>,
}

impl CellDefaults {
    fn cell(self, mut look: Look) -> Cell {
        if look.padding == Sides::default() {
            look.padding = Sides::all(self.padding);
        }
        if let Some(border) = self.border
            && look.border == Sides::default()
        {
            look.border = Sides::all(border);
        }
        Cell { look, ..Cell::new(Vec::new()) }
    }
}

#[derive(Clone, Copy, Debug)]
struct GroupState {
    kind: GroupKind,
    fill: Option<Color>,
    border: Sides<Border>,
    vertical: Option<VerticalAlign>,
    alignment: Alignment,
    first_row: usize,
}

#[derive(Clone, Copy, Debug)]
struct ColGroupState {
    span: u16,
    width: Option<Length>,
    has_cols: bool,
}

#[derive(Clone, Copy, Debug)]
struct RowStyle {
    fill: Option<Color>,
    border: Sides<Border>,
    height: Option<Px>,
    vertical: Option<VerticalAlign>,
    alignment: Alignment,
}

#[derive(Clone, Copy, Debug)]
enum RowPhase {
    Between,
    Open { style: RowStyle },
}

/// Explicit state machine of an open table container.
#[derive(Debug)]
pub(super) struct TableContainer {
    table: Table,
    foot_rows: Vec<Vec<Cell>>,
    pub caption: Vec<Block>,
    cells: CellDefaults,
    group: Option<GroupState>,
    colgroup: Option<ColGroupState>,
    row: RowPhase,
    in_cell: bool,
}

impl TableContainer {
    pub fn new(
        tag: &Tag,
        mut look: Look,
        alignment: Alignment,
        parent_alignment: Alignment,
        declared: &Declared,
        font: f32,
    ) -> Self {
        if alignment != parent_alignment {
            look.alignment = Some(alignment);
        }
        let attribute = |key: &str| tag.attribute(key).and_then(css::length);
        let collapse = declared.collapse == Some(true);
        let spacing = match (collapse, declared.spacing) {
            (true, _) => 0.0,
            (false, Some(spacing)) => spacing.px(font).unwrap_or(0.0),
            (false, None) => attribute("cellspacing").unwrap_or(2.0),
        };
        let border = attribute("border").filter(|width| *width > 0.0);
        let cells = CellDefaults {
            padding: Px::new(attribute("cellpadding").unwrap_or(1.0)),
            border: border.map(|_| Border { width: Px::new(1.0), color: Some(GRAY) }),
        };
        let table = Table { look, spacing: Px::new(spacing), collapse, col_widths: Vec::new(), rows: Vec::new() };
        Self {
            table,
            foot_rows: Vec::new(),
            caption: Vec::new(),
            cells,
            group: None,
            colgroup: None,
            row: RowPhase::Between,
            in_cell: false,
        }
    }

    /// Whether a cell (`<td>`, `<th>` or `display: table-cell`) is currently open inside this
    /// table. When true, nested blocks, frames, flex rows and inner tables belong inside that cell.
    pub fn in_cell(&self) -> bool {
        self.in_cell
    }

    /// Alignment active for whatever opens next in this table. A closed cell's alignment never
    /// leaks out to subsequent rows or row-groups.
    pub fn alignment(&self, table_alignment: Alignment) -> Alignment {
        if self.in_cell
            && let Some(cell_align) = self.active_rows().last().and_then(|r| r.last()).and_then(|c| c.look.alignment)
        {
            return cell_align;
        }
        self.outer_alignment(table_alignment)
    }

    fn outer_alignment(&self, table_alignment: Alignment) -> Alignment {
        match self.row {
            RowPhase::Open { style } => style.alignment,
            RowPhase::Between => self.group.map_or(table_alignment, |group| group.alignment),
        }
    }

    /// Block list of the active cell, generating an anonymous row and cell (CSS 2.1 §17.2.1) if
    /// content was written directly inside a CSS `display: table` or `display: table-row` box.
    pub fn blocks(&mut self, table_alignment: Alignment) -> &mut Vec<Block> {
        if !self.in_cell {
            let align = self.outer_alignment(table_alignment);
            self.open_cell(false, &Tag::default(), Look::default(), align, None, table_alignment);
        }
        let cells = self.cells;
        let rows = self.active_rows_mut();
        if rows.is_empty() {
            rows.push(Vec::new());
        }
        let last_row = rows.len() - 1;
        if rows[last_row].is_empty() {
            rows[last_row].push(cells.cell(Look::default()));
        }
        let last_cell = rows[last_row].len() - 1;
        &mut rows[last_row][last_cell].blocks
    }

    pub fn open_group(&mut self, kind: GroupKind, look: &Look, alignment: Alignment, vertical: Option<VerticalAlign>) {
        self.close_colgroup();
        self.close_group();
        let first_row = match kind {
            GroupKind::Foot => self.foot_rows.len(),
            GroupKind::Head | GroupKind::Body => self.table.rows.len(),
        };
        self.group = Some(GroupState { kind, fill: look.fill, border: look.border, vertical, alignment, first_row });
    }

    pub fn close_group(&mut self) {
        self.close_row();
        let Some(group) = self.group.take() else { return };
        let rows = match group.kind {
            GroupKind::Foot => &mut self.foot_rows,
            GroupKind::Head | GroupKind::Body => &mut self.table.rows,
        };
        apply_group_borders(&mut rows[group.first_row..], group.border);
    }

    pub fn open_colgroup(&mut self, tag: &Tag, look: &Look) {
        self.close_colgroup();
        let span = parse_span(tag, "span");
        self.colgroup = Some(ColGroupState { span, width: look.width, has_cols: false });
    }

    pub fn add_col(&mut self, tag: &Tag, look: &Look) {
        let span = parse_span(tag, "span");
        let width = look.width.or_else(|| self.colgroup.as_ref().and_then(|cg| cg.width));
        if let Some(cg) = &mut self.colgroup {
            cg.has_cols = true;
        }
        self.push_cols(span, width);
    }

    pub fn close_colgroup(&mut self) {
        if let Some(cg) = self.colgroup.take()
            && !cg.has_cols
        {
            self.push_cols(cg.span, cg.width);
        }
    }

    fn push_cols(&mut self, span: u16, width: Option<Length>) {
        let room = usize::from(MAX_SPAN).saturating_sub(self.table.col_widths.len());
        let count = usize::from(span).min(room);
        self.table.col_widths.extend(std::iter::repeat_n(width, count));
    }

    pub fn open_row(&mut self, look: &Look, alignment: Alignment, vertical: Option<VerticalAlign>) {
        self.close_colgroup();
        self.close_row();
        self.active_rows_mut().push(Vec::new());
        let group = self.group.as_ref();
        let style = RowStyle {
            fill: look.fill.or_else(|| group.and_then(|g| g.fill)),
            border: look.border,
            height: look.height,
            vertical: vertical.or_else(|| group.and_then(|g| g.vertical)),
            alignment,
        };
        self.row = RowPhase::Open { style };
    }

    pub fn close_row(&mut self) {
        self.in_cell = false;
        let RowPhase::Open { style } = std::mem::replace(&mut self.row, RowPhase::Between) else { return };
        if let Some(row) = self.active_rows_mut().last_mut() {
            apply_row_borders(row, style.border);
        }
    }

    pub fn open_cell(
        &mut self,
        header: bool,
        tag: &Tag,
        mut look: Look,
        alignment: Alignment,
        vertical: Option<VerticalAlign>,
        table_alignment: Alignment,
    ) {
        self.close_colgroup();
        self.in_cell = false;
        if matches!(self.row, RowPhase::Between) {
            self.active_rows_mut().push(Vec::new());
            let group = self.group.as_ref();
            let style = RowStyle {
                fill: group.and_then(|g| g.fill),
                border: Sides::default(),
                height: None,
                vertical: group.and_then(|g| g.vertical),
                alignment: group.map_or(table_alignment, |g| g.alignment),
            };
            self.row = RowPhase::Open { style };
        }
        let RowPhase::Open { style: row_style } = self.row else { return };
        if alignment != table_alignment {
            look.alignment = Some(alignment);
        }
        look.fill = look.fill.or(row_style.fill);
        look.height = match (look.height, row_style.height) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        };
        let mut cell = self.cells.cell(look);
        cell.header = header;
        cell.span = parse_span(tag, "colspan");
        cell.rows = if tag.attribute("rowspan").is_some_and(|n| n.trim() == "0") {
            MAX_SPAN
        } else {
            parse_span(tag, "rowspan")
        };
        cell.vertical = vertical.or(row_style.vertical).unwrap_or_default();
        if let Some(row) = self.active_rows_mut().last_mut() {
            row.push(cell);
            self.in_cell = true;
        }
    }

    pub fn close_cell(&mut self) {
        self.in_cell = false;
    }

    pub fn finish(mut self) -> (Option<Table>, Vec<Block>) {
        self.close_colgroup();
        self.close_group();
        self.table.rows.extend(self.foot_rows);
        self.table.rows.retain(|row| !row.is_empty());
        if self.table.collapse && !self.table.rows.is_empty() {
            collapse_shared_borders(&mut self.table);
        }
        let table = (!self.table.rows.is_empty()).then_some(self.table);
        (table, self.caption)
    }

    fn active_rows(&self) -> &Vec<Vec<Cell>> {
        match self.group {
            Some(GroupState { kind: GroupKind::Foot, .. }) => &self.foot_rows,
            _ => &self.table.rows,
        }
    }

    fn active_rows_mut(&mut self) -> &mut Vec<Vec<Cell>> {
        match self.group {
            Some(GroupState { kind: GroupKind::Foot, .. }) => &mut self.foot_rows,
            _ => &mut self.table.rows,
        }
    }
}

fn parse_span(tag: &Tag, key: &str) -> u16 {
    tag.attribute(key)
        .and_then(|n| n.trim().parse::<u32>().ok())
        .filter(|&n| n >= 1)
        .map_or(1, |n| n.min(u32::from(MAX_SPAN)) as u16)
}

fn apply_row_borders(cells: &mut [Cell], border: Sides<Border>) {
    let last = cells.len().checked_sub(1);
    for (idx, cell) in cells.iter_mut().enumerate() {
        if border.top.shows() && !cell.look.border.top.shows() {
            cell.look.border.top = border.top;
        }
        if border.bottom.shows() && !cell.look.border.bottom.shows() {
            cell.look.border.bottom = border.bottom;
        }
        if idx == 0 && border.left.shows() && !cell.look.border.left.shows() {
            cell.look.border.left = border.left;
        }
        if Some(idx) == last && border.right.shows() && !cell.look.border.right.shows() {
            cell.look.border.right = border.right;
        }
    }
}

fn apply_group_borders(rows: &mut [Vec<Cell>], border: Sides<Border>) {
    let non_empty: Vec<usize> = rows.iter().enumerate().filter_map(|(i, r)| (!r.is_empty()).then_some(i)).collect();
    let (Some(&first), Some(&last)) = (non_empty.first(), non_empty.last()) else { return };
    for &r in &non_empty {
        let row = &mut rows[r];
        let end = row.len().saturating_sub(1);
        for (c, cell) in row.iter_mut().enumerate() {
            if r == first && border.top.shows() && !cell.look.border.top.shows() {
                cell.look.border.top = border.top;
            }
            if r == last && border.bottom.shows() && !cell.look.border.bottom.shows() {
                cell.look.border.bottom = border.bottom;
            }
            if c == 0 && border.left.shows() && !cell.look.border.left.shows() {
                cell.look.border.left = border.left;
            }
            if c == end && border.right.shows() && !cell.look.border.right.shows() {
                cell.look.border.right = border.right;
            }
        }
    }
}

/// Deduplicates touching cell and table frame lines when `border-collapse: collapse` is set so
/// adjacent 1 px rules draw as a single 1 px hairline rather than a 2 px double border.
fn collapse_shared_borders(table: &mut Table) {
    #[derive(Clone, Copy)]
    struct Slot {
        row_vec: usize,
        cell_idx: usize,
        col: usize,
        cols: usize,
        row: usize,
        rows: usize,
    }

    let mut slots = Vec::new();
    let mut covered: Vec<usize> = Vec::new();
    let total_rows = table.rows.len();
    for (r_idx, cells) in table.rows.iter().enumerate() {
        let mut column = 0;
        for (c_idx, cell) in cells.iter().enumerate() {
            while covered.get(column).is_some_and(|&left| left > 0) {
                column += 1;
            }
            let cols = usize::from(cell.span.clamp(1, MAX_SPAN));
            let rows = usize::from(cell.rows.clamp(1, MAX_SPAN)).min(total_rows - r_idx);
            if covered.len() < column + cols {
                covered.resize(column + cols, 0);
            }
            covered[column..column + cols].iter_mut().for_each(|left| *left = (*left).max(rows));
            slots.push(Slot { row_vec: r_idx, cell_idx: c_idx, col: column, cols, row: r_idx, rows });
            column += cols;
        }
        covered.iter_mut().for_each(|left| *left = left.saturating_sub(1));
    }
    let total_cols = slots.iter().map(|s| s.col + s.cols).max().unwrap_or(0);

    // Outer table edges vs boundary cells.
    let outer = table.look.border;
    for s in &slots {
        let cell_border = &mut table.rows[s.row_vec][s.cell_idx].look.border;
        if s.row == 0 && outer.top.shows() && cell_border.top.width <= outer.top.width {
            cell_border.top = Border::default();
        }
        if s.row + s.rows == total_rows && outer.bottom.shows() && cell_border.bottom.width <= outer.bottom.width {
            cell_border.bottom = Border::default();
        }
        if s.col == 0 && outer.left.shows() && cell_border.left.width <= outer.left.width {
            cell_border.left = Border::default();
        }
        if s.col + s.cols == total_cols && outer.right.shows() && cell_border.right.width <= outer.right.width {
            cell_border.right = Border::default();
        }
    }

    // Index cells by their top-left `(row, col)` so neighbor lookups stay linear in cell count.
    let mut by_start: HashMap<(usize, usize), usize> = HashMap::with_capacity(slots.len());
    for (idx, s) in slots.iter().enumerate() {
        by_start.insert((s.row, s.col), idx);
    }

    for i in 0..slots.len() {
        let a = slots[i];
        let bottom = table.rows[a.row_vec][a.cell_idx].look.border.bottom;
        if bottom.shows() {
            // Walk cells starting directly below `a` across `a.col..a.col + a.cols`.
            let mut col = a.col;
            let mut below = Vec::new();
            while col < a.col + a.cols {
                let Some(&j) = by_start.get(&(a.row + a.rows, col)) else {
                    below.clear();
                    break;
                };
                let b = slots[j];
                if b.col + b.cols > a.col + a.cols || !table.rows[b.row_vec][b.cell_idx].look.border.top.shows() {
                    below.clear();
                    break;
                }
                below.push(j);
                col += b.cols;
            }
            if !below.is_empty() {
                let all_at_least = below
                    .iter()
                    .all(|&j| table.rows[slots[j].row_vec][slots[j].cell_idx].look.border.top.width >= bottom.width);
                if below.len() == 1 && !all_at_least {
                    let b = slots[below[0]];
                    table.rows[b.row_vec][b.cell_idx].look.border.top = Border::default();
                } else if all_at_least {
                    table.rows[a.row_vec][a.cell_idx].look.border.bottom = Border::default();
                }
            }
        }

        let right = table.rows[a.row_vec][a.cell_idx].look.border.right;
        if right.shows()
            && let Some(&j) = by_start.get(&(a.row, a.col + a.cols))
        {
            let b = slots[j];
            if b.rows == a.rows {
                let left = table.rows[b.row_vec][b.cell_idx].look.border.left;
                if left.shows() {
                    if right.width >= left.width {
                        table.rows[b.row_vec][b.cell_idx].look.border.left = Border::default();
                    } else {
                        table.rows[a.row_vec][a.cell_idx].look.border.right = Border::default();
                    }
                }
            }
        }
    }
}
