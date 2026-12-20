//! The list's lines: its rows, newest first, each run of them under a header naming the period
//! their mail came in ([`Period`]): Today, Yesterday, the week before, then month by month, as
//! Notion Mail and Apple's lists head theirs. A header stays at the top of the list while the rows
//! under it scroll by, until the next one pushes it out.

use std::ops::Range;

use ore_core::MessageId;
use ore_ui::format::Period;
use ore_ui::space;
use rune::{El, row, text};
use rune_kit::Kit;

/// A line of the list: a period's header, or a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Line {
    Header(Period),
    Row(MessageId),
}

/// The list's lines, and which of them are headers.
#[derive(Debug, Default)]
pub(crate) struct Lines {
    lines: Vec<Line>,
    /// Where each header stands among the lines, in order.
    headers: Vec<usize>,
}

impl Lines {
    /// `rows`, newest first, each run of them that `period` puts in one period under its header.
    /// A row whose period isn't to be had stays under the header before it.
    pub(crate) fn of(rows: &[MessageId], period: impl Fn(MessageId) -> Option<Period>) -> Self {
        let mut lines = Self { lines: Vec::with_capacity(rows.len() + HEADERS_EXPECTED), headers: Vec::new() };
        let mut headed: Vec<Period> = Vec::new();
        for &row in rows {
            // Newest first, a period's rows lie together: one already headed heads none again.
            if let Some(period) = period(row).filter(|period| !headed.contains(period)) {
                headed.push(period);
                lines.headers.push(lines.lines.len());
                lines.lines.push(Line::Header(period));
            }
            lines.lines.push(Line::Row(row));
        }
        lines
    }

    pub(crate) fn get(&self, line: usize) -> Option<Line> {
        self.lines.get(line).copied()
    }

    pub(crate) fn len(&self) -> usize {
        self.lines.len()
    }

    /// Where the headers stand among the lines.
    pub(crate) fn headers(&self) -> &[usize] {
        &self.headers
    }

    /// Where the rows among `lines` stand among the rows: what the list reads of the lines Rune
    /// reports on screen. Lines past the end (a footer's) hold none.
    pub(crate) fn rows_among(&self, lines: Range<usize>) -> Range<usize> {
        let end = self.rows_before(lines.end);
        self.rows_before(lines.start).min(end)..end
    }

    /// How many rows lie before line `line`: every row, from the end on.
    fn rows_before(&self, line: usize) -> usize {
        let line = line.min(self.lines.len());
        line - self.headers.partition_point(|&header| header < line)
    }
}

/// How many headers a list is laid out for before it has to grow: today, yesterday, the week,
/// and a few months.
const HEADERS_EXPECTED: usize = 8;

/// How tall a header is, whatever the rows' density: a caption and the space round it.
pub const HEADER_HEIGHT: f32 = 4.0 * space::GRID;

/// The header's key in the virtual list: stable for its period, however the rows under it change.
pub(crate) fn key(period: Period) -> String {
    match period {
        Period::Today => "message-period-today".to_owned(),
        Period::Yesterday => "message-period-yesterday".to_owned(),
        Period::Week => "message-period-week".to_owned(),
        Period::Month { first, .. } => format!("message-period-{}", first.strftime("%Y-%m")),
    }
}

/// `period`'s header, its title in the muted ink of a section's, as Settings heads its sections,
/// level with the rows' faces and nearer the rows under it than those above. The pane's own fill,
/// so the rows that scroll under it while it is held at the top go under the page, not through it.
pub(crate) fn header(period: Period, k: &Kit) -> El {
    let title = period.title();
    row()
        .key(key(period))
        .w_full()
        .h(HEADER_HEIGHT)
        .px(space::SM + space::XS)
        .pb(space::XS)
        .items_end()
        .fill(k.c.bg_base)
        .role("heading")
        .label(title.clone())
        .child(text(title).font(k.ty.small_medium).color(k.c.text_muted).a11y_hidden())
}

#[cfg(test)]
mod tests;
