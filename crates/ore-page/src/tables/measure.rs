//! Intrinsic `[min_content, max_content]` width measurement of table cells and the blocks inside
//! them, matching how [`Page`] draws text, inline pictures, boxes, lists, quotes and nested tables
//! so the W3C CSS 2.1 §17.5.2.2 automatic table layout solver works from true shaped metrics.

use std::borrow::Cow;
use std::ops::Range;

use ore_core::document::{Atom, Block, Cell, Frame, Length, Look, Margin, Px, Row, Table, Text};
use ore_ui::{prose, space};
use rune::text::{InlineBox, RichLayoutOptions, measure, measure_inline, measure_styled};
use rune::{TextCase, TextStyle};

use super::super::boxes::taken_across;
use super::super::pictures::Standing;
use super::super::text::PreparedText;
use super::super::{Page, Setting};
use super::{ColSpec, solve_specs};
use crate::Source;

/// Bound on nested-table measurement recursion so crafted deep tables finish immediately.
const MAX_DEPTH: usize = 24;

impl<H: 'static, S: Source<H>> Page<'_, H, S> {
    /// Measures `[min_content, max_content]` outer width of `cell` in points.
    pub(super) fn cell_widths_at(&self, cell: &Cell, setting: Setting, depth: usize) -> [f32; 2] {
        let inset = taken_across(&cell.look);
        if !cell.holds() || depth >= MAX_DEPTH {
            let least = cell.look.min_width.map_or(0.0, Px::get);
            let asked = match cell.look.width {
                Some(Length::Px(px)) => px.get(),
                _ => 0.0,
            };
            let max = asked.max(least);
            return [least, max];
        }
        let inner_setting = Setting { room: None, ..setting.within(&cell.look) };
        let [in_min, in_max] = self.blocks_widths(&cell.blocks, inner_setting, depth + 1);
        let empty_visual = in_max == 0.0 && !cell.look.paints() && inset == 0.0;
        let mut min_w = if empty_visual { 0.0 } else { in_min + inset };
        let mut max_w = if empty_visual { 0.0 } else { (in_max + inset).max(min_w) };
        if let Some(Length::Px(most)) = cell.look.max_width {
            max_w = max_w.min(most.get());
            min_w = min_w.min(max_w);
        }
        if let Some(least) = cell.look.min_width {
            min_w = min_w.max(least.get());
            max_w = max_w.max(min_w);
        }
        if let Some(Length::Px(asked)) = cell.look.width {
            // In CSS 2.1 §17.5.2.2, a cell's pixel `width` raises its preferred width without
            // shrinking `min_content` below unbreakable words (`<td width="1">Status</td>`).
            max_w = max_w.max(asked.get());
        }
        [min_w, max_w]
    }

    fn blocks_widths(&self, blocks: &[Block], setting: Setting, depth: usize) -> [f32; 2] {
        if depth >= MAX_DEPTH {
            return [0.0, 0.0];
        }
        let mut min_w = 0.0_f32;
        let mut max_w = 0.0_f32;
        for block in blocks {
            let [b_min, b_max] = self.block_widths(block, setting, depth);
            min_w = min_w.max(b_min);
            max_w = max_w.max(b_max);
        }
        [min_w, max_w.max(min_w)]
    }

    fn block_widths(&self, block: &Block, setting: Setting, depth: usize) -> [f32; 2] {
        let (k, scale) = (self.k, self.scale);
        match block {
            Block::Paragraph(text) => self.text_widths(text, prose::body(k, scale), setting),
            Block::Heading(heading) => {
                let style =
                    TextStyle { weight: prose::body(k, scale).weight, ..prose::heading(k, heading.level, scale) };
                self.text_widths(&heading.text, style, setting)
            }
            Block::Preformatted(text) => {
                // Preformatted blocks sit inside `.scroll_x()`, so they ask for their full line
                // width when room allows without forcing the column wider than the pane.
                let [_, full] = self.text_widths(text, prose::preformatted(k, scale), setting);
                [0.0, full]
            }
            Block::Quote(inner) => {
                let [in_min, in_max] = self.blocks_widths(inner, setting.indented(space::MD), depth + 1);
                [in_min + space::MD, in_max + space::MD]
            }
            Block::List(list) => {
                let widest = match list.kind {
                    ore_core::document::ListKind::Bullets => 1,
                    ore_core::document::ListKind::Numbers { start } => {
                        let last = u64::from(start) + list.items.len().saturating_sub(1) as u64;
                        format!("{last}.").chars().count().max(1)
                    }
                };
                let indent = scale.length(space::MD.max(widest as f32 * space::SM)) + space::SM;
                let inner_setting = setting.indented(indent);
                let mut min_w = 0.0_f32;
                let mut max_w = 0.0_f32;
                for item in &list.items {
                    let [i_min, i_max] = self.blocks_widths(item, inner_setting, depth + 1);
                    min_w = min_w.max(i_min);
                    max_w = max_w.max(i_max);
                }
                [min_w + indent, max_w + indent]
            }
            Block::Table(table) => self.nested_table_widths(table, setting, depth + 1),
            Block::Inline(atoms) => {
                let mut min_w = 0.0_f32;
                let mut max_w = 0.0_f32;
                for (i, atom) in atoms.iter().enumerate() {
                    let [a_min, a_max] = match atom {
                        Atom::Image(image) => self.picture_widths(image),
                        Atom::Frame(frame) => self.frame_widths(frame, setting, depth + 1),
                    };
                    min_w = min_w.max(a_min);
                    if i > 0 {
                        max_w += space::XS;
                    }
                    max_w += a_max;
                }
                [min_w, max_w.max(min_w)]
            }
            Block::Image(image) => self.picture_widths(image),
            Block::Frame(frame) => self.frame_widths(frame, setting, depth + 1),
            Block::Row(row) => self.row_widths(row, setting, depth + 1),
            Block::Rule | Block::Space(_) => [0.0, 0.0],
        }
    }

    fn frame_widths(&self, frame: &Frame, setting: Setting, depth: usize) -> [f32; 2] {
        let inner = self.blocks_widths(&frame.blocks, setting.within(&frame.look), depth);
        constrain_box(&frame.look, inner)
    }

    fn row_widths(&self, row: &Row, setting: Setting, depth: usize) -> [f32; 2] {
        let gap = row.gap.get();
        let gaps = gap * row.items.len().saturating_sub(1) as f32;
        let mut min_sum = 0.0_f32;
        let mut min_max = 0.0_f32;
        let mut max_sum = 0.0_f32;
        for item in &row.items {
            let [i_min, i_max] = self.frame_widths(item, setting.within(&row.look), depth);
            min_sum += i_min;
            min_max = min_max.max(i_min);
            max_sum += i_max;
        }
        let inner_min = if row.wrap { min_max } else { min_sum + gaps };
        let inner_max = (max_sum + gaps).max(inner_min);
        constrain_box(&row.look, [inner_min, inner_max])
    }

    fn nested_table_widths(&self, table: &Table, setting: Setting, depth: usize) -> [f32; 2] {
        if depth >= MAX_DEPTH {
            return [0.0, 0.0];
        }
        let specs: Vec<ColSpec> = solve_specs(self, table, setting, depth);
        let spacing = table.spacing.get();
        let gaps = spacing * (specs.len() + 1) as f32;
        let min_cols: f32 = specs.iter().map(|s| s.min).sum();
        let max_cols: f32 = specs.iter().map(|s| s.px.map_or(s.max, |px| px.max(s.min))).sum();
        constrain_box(&table.look, [min_cols + gaps, max_cols.max(min_cols) + gaps])
    }

    /// `[min_content, max_content]` width in points of `text` set in `style`.
    pub(super) fn text_widths(&self, text: &Text, style: TextStyle, setting: Setting) -> [f32; 2] {
        if text.is_empty() && text.pictures().is_empty() && text.boxes().is_empty() {
            return [0.0, 0.0];
        }
        let PreparedText { block, spans, cases, letters, .. } = self.prepare_text(text, style, setting.ink);
        let cased = apply_cases(text.content(), &cases);
        let mut inline_boxes: Vec<(usize, InlineBox)> = Vec::new();
        let mut apart_min = 0.0_f32;
        let mut apart_max = 0.0_f32;
        for picture in text.pictures() {
            match self.standing(&picture.image, Setting { room: None, ..setting }) {
                Standing::In([w, h]) => inline_boxes.push((picture.at, InlineBox::new(w, h))),
                Standing::Apart => {
                    let [p_min, p_max] = self.picture_widths(&picture.image);
                    apart_min = apart_min.max(p_min);
                    apart_max = apart_max.max(p_max);
                }
                Standing::Nothing => {}
            }
        }
        for boxed in text.boxes() {
            if let Some([w, h]) = self.inline_box_size(&boxed.frame, setting) {
                inline_boxes.push((boxed.at, InlineBox::new(w, h)));
            }
        }
        inline_boxes.sort_by_key(|(at, _)| *at);
        let measure_at = |max_width: Option<f32>| -> f32 {
            if inline_boxes.is_empty() && letters.is_empty() {
                measure(&cased, &spans, block, max_width).0
            } else if inline_boxes.is_empty() {
                measure_styled(&cased, &spans, &letters, block, max_width, RichLayoutOptions::default()).0
            } else if letters.is_empty() {
                measure_inline(&cased, &spans, &inline_boxes, block, max_width).0
            } else {
                let text_w = measure_styled(&cased, &spans, &letters, block, max_width, RichLayoutOptions::default()).0;
                let boxes_w: f32 = inline_boxes.iter().map(|(_, b)| b.width()).sum();
                match max_width {
                    None => text_w + boxes_w,
                    Some(_) => text_w.max(inline_boxes.iter().map(|(_, b)| b.width()).fold(0.0, f32::max)),
                }
            }
        };
        let mut min_w = measure_at(Some(0.0)).max(apart_min);
        let mut max_w = measure_at(None).max(apart_max);
        for run in text.unbroken() {
            let slice = text.slice(run.clone());
            let PreparedText { block: run_block, spans: run_spans, cases: run_cases, letters: run_letters, .. } =
                self.prepare_text(&slice, style, setting.ink);
            let run_cased = apply_cases(slice.content(), &run_cases);
            let unbroken_w = if run_letters.is_empty() {
                measure(&run_cased, &run_spans, run_block, None).0
            } else {
                measure_styled(&run_cased, &run_spans, &run_letters, run_block, None, RichLayoutOptions::default()).0
            };
            min_w = min_w.max(unbroken_w);
        }
        max_w = max_w.max(min_w);
        [min_w, max_w]
    }
}

fn constrain_box(look: &Look, [in_min, in_max]: [f32; 2]) -> [f32; 2] {
    let inset = taken_across(look);
    let margins = margin_px(look.margin_left) + margin_px(look.margin_right);
    let mut min_w = in_min + inset;
    let mut max_w = (in_max + inset).max(min_w);
    if let Some(Length::Px(px)) = look.width {
        max_w = px.get();
        min_w = min_w.min(max_w);
    }
    if let Some(Length::Px(most)) = look.max_width {
        max_w = max_w.min(most.get());
        min_w = min_w.min(max_w);
    }
    if let Some(least) = look.min_width {
        min_w = min_w.max(least.get());
        max_w = max_w.max(min_w);
    }
    [min_w + margins, max_w.max(min_w) + margins]
}

fn margin_px(margin: Margin) -> f32 {
    match margin {
        Margin::Px(px) => px.get(),
        Margin::None | Margin::Auto => 0.0,
    }
}

fn apply_cases<'t>(content: &'t str, cases: &[(Range<usize>, TextCase)]) -> Cow<'t, str> {
    if cases.is_empty() {
        return Cow::Borrowed(content);
    }
    let mut out = content.to_owned();
    for (range, case) in cases {
        if let Some(slice) = out.get_mut(range.clone()) {
            match case {
                TextCase::Uppercase => slice.make_ascii_uppercase(),
                TextCase::Lowercase => slice.make_ascii_lowercase(),
            }
        }
    }
    Cow::Owned(out)
}
