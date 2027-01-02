//! The list's lines: its rows, newest first, each run of them under a header naming the period
//! their mail came in ([`Period`]): Today, Yesterday, the week before, then month by month, as
//! Notion Mail and Apple's lists head theirs. A header stays at the top of the list while the rows
//! under it scroll by, until the next one pushes it out.

use std::ops::Range;

use ore_ui::format::Period;
use ore_ui::space;
use rune::{El, Live, LiveText, col, row, text};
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

    /// How far below the top of the list header `header` lies, its rows `row` tall: the foot of the
    /// list past the last.
    fn top_of(&self, header: usize, row: f32) -> f32 {
        let above = self.headers.get(header).map_or(self.rows, |line| line - header);
        header as f32 * HEADER_HEIGHT + above as f32 * row
    }

    /// The lines at least partly between `top` and `bottom`, both as far below the top of the list, its
    /// rows `row` tall. They go on past the last, as places of rows to come do.
    pub(crate) fn between(&self, top: f32, bottom: f32, row: f32) -> Range<usize> {
        let first = self.line_at(top, row);
        first..self.line_at(bottom, row).max(first) + 1
    }

    /// The header over what lies `down` from the top of the list, its rows `row` tall, or there itself,
    /// by its place among the headers.
    fn header_over(&self, down: f32, row: f32) -> usize {
        (1..self.headers.len()).take_while(|&next| self.top_of(next, row) <= down).count()
    }

    /// The line `down` from the top of the list, its rows `row` tall.
    fn line_at(&self, down: f32, row: f32) -> usize {
        let header = self.header_over(down, row);
        let under = down - self.top_of(header, row) - HEADER_HEIGHT;
        let rows = if under < 0.0 { 0 } else { 1 + (under / row) as usize };
        self.headers.get(header).copied().unwrap_or_default() + rows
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

/// The header of the period at the top of the screen once its own line scrolled off it, held there until
/// the next one pushes it out. It lies over the lines and follows the scroll by itself, as Rune draws
/// every row again, each frame, where one of the lines is held
/// ([`virtual_sticky_headers`](El::virtual_sticky_headers)).
pub(crate) struct Held {
    title: LiveText,
    /// How far down it is from the top of the screen: none, or up, as it is pushed out; all the way,
    /// while the line it stands for is there itself.
    down: Live<[f32; 2]>,
}

impl Default for Held {
    fn default() -> Self {
        Self { title: LiveText::new(""), down: Live::new([0.0, -HEADER_HEIGHT]) }
    }
}

impl Held {
    /// Takes its place over `lines`, scrolled `top` down, their rows `row` tall.
    pub(crate) fn follow(&self, lines: &Lines, top: f32, row: f32) {
        let header = lines.header_over(top, row);
        let Some(period) = lines.periods.get(header) else { return };
        let next = (header + 1 < lines.headers.len()).then(|| lines.top_of(header + 1, row) - top);
        let shows_itself = lines.top_of(header, row) >= top;
        let pushed = next.map_or(0.0, |next| (next - HEADER_HEIGHT).min(0.0));
        self.title.set(period.title());
        self.down.set([0.0, if shows_itself { -HEADER_HEIGHT } else { pushed }]);
    }

    /// It at the top of the list, taking no room there. The line it stands for is the one read out.
    pub(crate) fn view(&self, k: &Kit) -> El {
        let title = text("").live_text(&self.title).w_full();
        let header = headed(title, k).key(HELD).live_offset(&self.down).pin(Some(0.0), Some(0.0), None, Some(0.0));
        col().w_full().h(0.0).sticky_top(0.0).a11y_hidden().child(header)
    }
}

/// How tall a header is, whatever the rows' density: a caption and the space round it.
pub const HEADER_HEIGHT: f32 = 4.0 * space::GRID;

/// The key of the header held at the top of the list.
pub(crate) const HELD: &str = "message-period-held";

/// The header's key in the virtual list: stable for its period, however the rows under it change.
pub(crate) fn key(period: Period) -> String {
    match period {
        Period::Today => "message-period-today".to_owned(),
        Period::Yesterday => "message-period-yesterday".to_owned(),
        Period::Week => "message-period-week".to_owned(),
        Period::Month { first, .. } => format!("message-period-{}", first.strftime("%Y-%m")),
    }
}

/// `period`'s header.
pub(crate) fn header(period: Period, k: &Kit) -> El {
    let title = period.title();
    headed(text(title.clone()).a11y_hidden(), k).key(key(period)).role("heading").label(title)
}

/// A header saying `title` in the muted ink of a section's, as Settings heads its sections, level with
/// the rows' faces and nearer the rows under it than those above. The pane's own fill, so the rows that
/// scroll under it while it is held at the top go under the page, not through it.
fn headed(title: El, k: &Kit) -> El {
    row()
        .w_full()
        .h(HEADER_HEIGHT)
        .px(space::SM + space::XS)
        .pb(space::XS)
        .items_end()
        .fill(k.c.bg_base)
        .child(title.font(k.ty.small_medium).color(k.c.text_muted))
}

#[cfg(test)]
mod tests;
