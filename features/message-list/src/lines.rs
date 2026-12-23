//! The list's lines: its rows, newest first, each run of them under a header naming the period
//! their mail came in ([`Period`]): Today, Yesterday, the week before, then month by month, as
//! Notion Mail and Apple's lists head theirs. A header stays at the top of the list while the rows
//! under it scroll by, until the next one pushes it out.

use std::ops::Range;

use ore_ui::format::Period;
use ore_ui::space;
use rune::{El, row, text};
use rune_kit::Kit;

/// A line of the list: a period's header, or a row, by its place among the rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Line {
    Header(Period),
    Row(usize),
}

/// How the list's rows lie under their headers.
#[derive(Debug, Default)]
pub(crate) struct Lines {
    /// How many rows there are.
    rows: usize,
    /// The period each header names, in order.
    periods: Vec<Period>,
    /// Where each header stands among the lines.
    headers: Vec<usize>,
}

impl Lines {
    /// `rows`, each run of them that `period` puts in one period under its header. They lie newest
    /// first, so a period's lie together, and where each ends is found without asking after every row.
    pub(crate) fn of<R>(rows: &[R], period: impl Fn(&R) -> Period) -> Self {
        let mut lines = Self { rows: rows.len(), ..Self::default() };
        let mut row = 0;
        while let Some(first) = rows.get(row) {
            let here = period(first);
            lines.headers.push(row + lines.headers.len());
            lines.periods.push(here);
            row += rows[row..].partition_point(|row| period(row) == here);
        }
        lines
    }

    pub(crate) fn get(&self, line: usize) -> Option<Line> {
        match self.headers.binary_search(&line) {
            Ok(header) => Some(Line::Header(self.periods[header])),
            Err(above) => (line < self.len()).then(|| Line::Row(line - above)),
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.rows + self.headers.len()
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
        let line = line.min(self.len());
        line - self.headers.partition_point(|&header| header < line)
    }
}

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
