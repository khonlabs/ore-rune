//! Where occurrences sit on screen: timed ones in a day's column of the time grid, side by side
//! where they overlap; all-day ones, and timed ones a day or longer, as bars across days; and a
//! month view's week, bars and each day's events in rows, with what doesn't fit counted.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Span};

use crate::event::EventId;
use crate::occurrence::Occurrence;
use crate::time::{EventTime, add_days, start_of};

/// Minutes in a day of the time grid.
pub const MINUTES_PER_DAY: i32 = 1_440;

/// An occurrence's part of one day in the time grid, in minutes of that day's clock (0 to 1,440).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GridItem<'a> {
    pub occurrence: &'a Occurrence,
    pub start: i32,
    pub end: i32,
}

/// Where a day's column of the time grid draws an item: the minutes it is drawn over
/// ([`drawn_minutes`]), its first column of `columns` and how many it spans.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    pub start: i32,
    pub end: i32,
    pub column: usize,
    pub span: usize,
    pub columns: usize,
}

/// The parts of `occurrences` on `day` that the time grid shows: timed ones shorter than a day
/// (longer ones are bars), cut at the day's midnights in `zone`. Minutes are the clock's, so on a
/// day the clocks change the hours stay in their places.
pub fn grid_items<'a>(
    occurrences: impl IntoIterator<Item = &'a Occurrence>,
    day: Date,
    zone: &TimeZone,
) -> Vec<GridItem<'a>> {
    let on_the_grid = |occurrence: &'a Occurrence| {
        let [start, end] = grid_minutes(&occurrence.time, day, zone)?;
        Some(GridItem { occurrence, start, end })
    };
    occurrences.into_iter().filter_map(on_the_grid).collect()
}

/// The minutes of `day`'s clock in `zone` that `time` takes in the time grid, from and to (0 to
/// 1,440); None when it isn't in that day's column: on other days, or a bar across days.
pub fn grid_minutes(time: &EventTime, day: Date, zone: &TimeZone) -> Option<[i32; 2]> {
    if is_spanning(time, zone) {
        return None;
    }
    let (day_start, next_day) = (start_of(day, zone), start_of(add_days(day, 1), zone));
    let minute_of = |at| {
        let local = zone.to_datetime(at);
        i32::from(local.hour()) * 60 + i32::from(local.minute())
    };
    let window = time.window(zone);
    let reaches = window.end > day_start || (window.end == window.start && window.start >= day_start);
    if window.start >= next_day || !reaches {
        return None;
    }
    let start = if window.start < day_start { 0 } else { minute_of(window.start) };
    let end = if window.end >= next_day { MINUTES_PER_DAY } else { minute_of(window.end) };
    Some([start, end.max(start)])
}

/// The minutes of a day that an item from minute `start` to `end` is drawn over: `minimum` of them
/// at least, from before its start where the day ends too soon after it.
pub fn drawn_minutes([start, end]: [i32; 2], minimum: i32) -> [i32; 2] {
    let start = start.min(MINUTES_PER_DAY - minimum);
    [start, end.max(start + minimum)]
}

/// Places `items` as Google Calendar does: overlapping items side by side, each as wide as it can
/// be without covering another. Items shorter than `minimum` minutes are drawn that tall, and make
/// room for each other as such.
pub fn place_in_grid<'a>(mut items: Vec<GridItem<'a>>, minimum: i32) -> Vec<(&'a Occurrence, Slot)> {
    items.sort_by(|a, b| (a.start, -a.end, a.occurrence.remote()).cmp(&(b.start, -b.end, b.occurrence.remote())));
    let mut placed = Vec::with_capacity(items.len());
    // The items that overlap one another, directly or through others, each with its column, and
    // when the last item of each column ends.
    let mut cluster: Vec<(GridItem, usize)> = Vec::new();
    let mut column_ends: Vec<i32> = Vec::new();
    for mut item in items {
        [item.start, item.end] = drawn_minutes([item.start, item.end], minimum);
        if column_ends.iter().all(|&end| end <= item.start) {
            placed.extend(widened(&cluster, column_ends.len()));
            cluster.clear();
            column_ends.clear();
        }
        let column = column_ends.iter().position(|&end| end <= item.start).unwrap_or(column_ends.len());
        if column == column_ends.len() {
            column_ends.push(0);
        }
        column_ends[column] = item.end;
        cluster.push((item, column));
    }
    placed.extend(widened(&cluster, column_ends.len()));
    placed
}

/// The items of `cluster`, each in its column of `columns`, widened into those on its right that
/// nothing overlapping it uses.
fn widened<'a>(cluster: &[(GridItem<'a>, usize)], columns: usize) -> impl Iterator<Item = (&'a Occurrence, Slot)> {
    cluster.iter().map(move |&(GridItem { occurrence, start, end }, column)| {
        let blocked =
            |next: usize| cluster.iter().any(|(other, at)| *at == next && other.start < end && other.end > start);
        let span = 1 + (column + 1..columns).take_while(|&next| !blocked(next)).count();
        (occurrence, Slot { start, end, column, span, columns })
    })
}

/// Whether an occurrence is drawn as a bar rather than in the time grid: all-day, or timed and a
/// day or longer. A day is the clock's, as the grid's is: midnight to midnight is a whole day even
/// when the clocks make it 23 hours, and 00:00 to 23:00 isn't when they make it 25.
pub fn is_spanning(time: &EventTime, zone: &TimeZone) -> bool {
    match time {
        EventTime::AllDay { .. } => true,
        EventTime::Timed { start, end, .. } => {
            let from = zone.to_datetime(*start);
            from.checked_add(Span::new().days(1)).is_ok_and(|a_day_on| zone.to_datetime(*end) >= a_day_on)
        }
    }
}

/// Whether an occurrence takes its days whole: all-day, or timed from midnight to midnight in
/// `zone`, as Google Calendar keeps all-day out of office and focus time.
pub fn takes_whole_days(time: &EventTime, zone: &TimeZone) -> bool {
    match time {
        EventTime::AllDay { .. } => true,
        EventTime::Timed { start, end, .. } => {
            let starts_a_day = |at| start_of(zone.to_datetime(at).date(), zone) == at;
            start < end && starts_a_day(*start) && starts_a_day(*end)
        }
    }
}

/// The first and last days an occurrence touches in `zone`; a timed one ending at midnight
/// doesn't touch the day it ends on.
pub fn days_of(time: &EventTime, zone: &TimeZone) -> (Date, Date) {
    match time {
        EventTime::AllDay { start, end } => (*start, add_days(*end, -1).max(*start)),
        EventTime::Timed { start, end, .. } => {
            let first = zone.to_datetime(*start).date();
            let last = if end > start {
                zone.to_datetime(end.saturating_sub(SignedDuration::from_nanos(1)).unwrap_or(*end)).date()
            } else {
                first
            };
            (first, last.max(first))
        }
    }
}

/// Which way a bar carries on beyond what shows of it: cut by the days shown, or hidden on a
/// crowded one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Continues {
    pub before: bool,
    pub after: bool,
}

/// A bar's days within a row of days, as column indices.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpanItem<'a> {
    pub occurrence: &'a Occurrence,
    pub first: usize,
    pub last: usize,
    pub continues: Continues,
}

/// The bars of `occurrences` in `days`, consecutive days that may leave out weekends, cut to them.
pub fn span_items<'a>(
    occurrences: impl IntoIterator<Item = &'a Occurrence>,
    days: &[Date],
    zone: &TimeZone,
) -> Vec<SpanItem<'a>> {
    occurrences
        .into_iter()
        .filter(|occurrence| is_spanning(&occurrence.time, zone))
        .filter_map(|occurrence| {
            let (first_day, last_day) = days_of(&occurrence.time, zone);
            let first = days.iter().position(|&day| day >= first_day)?;
            let last = days.iter().rposition(|&day| day <= last_day)?;
            (first <= last).then(|| SpanItem {
                occurrence,
                first,
                last,
                continues: Continues { before: first_day < days[first], after: last_day > days[last] },
            })
        })
        .collect()
}

/// A visible stretch of a bar in a month's week. A bar hidden on some of its days is drawn in
/// pieces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bar<'a> {
    pub occurrence: &'a Occurrence,
    pub first: usize,
    pub last: usize,
    pub row: usize,
    pub continues: Continues,
}

/// An event of a single day, a line in its day.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chip<'a> {
    pub occurrence: &'a Occurrence,
    pub column: usize,
    pub row: usize,
}

/// One week of the month view laid out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MonthRow<'a> {
    pub bars: Vec<Bar<'a>>,
    pub chips: Vec<Chip<'a>>,
    /// How many events each crowded day leaves out, by column.
    pub hidden: BTreeMap<usize, usize>,
    /// The row a crowded day's "N more" takes.
    pub more_row: usize,
}

impl MonthRow<'_> {
    /// The first of the week's `rows` that nothing but `moved` takes on any of the columns `first`
    /// to `last`: where an event carried there shows without covering another. None when every
    /// row is taken on one of them.
    pub fn free_row(&self, first: usize, last: usize, rows: usize, moved: &EventId) -> Option<usize> {
        let columns = first..=last;
        let bar_takes = |row: usize| {
            self.bars
                .iter()
                .any(|bar| bar.row == row && bar.first <= last && bar.last >= first && !bar.occurrence.is(moved))
        };
        let chip_takes = |row: usize| {
            self.chips
                .iter()
                .any(|chip| chip.row == row && columns.contains(&chip.column) && !chip.occurrence.is(moved))
        };
        let more_takes = |row: usize| row == self.more_row && self.hidden.keys().any(|column| columns.contains(column));
        (0..rows).find(|&row| !bar_takes(row) && !chip_takes(row) && !more_takes(row))
    }
}

/// Lays out one week of the month view, or the day and the week's all-day lane, whose days have bars
/// alone: bars in rows across it, each day's other events in the rows they leave, and "N more" in
/// the last row of a day with more than `rows` fit. Each day shows as many of its events as it has
/// room for, so a bar a crowded day leaves out carries on from the next with room for it.
///
/// `spans` are the week's bars ([`span_items`]), and `singles` holds each column's single-day
/// events in the order the day shows them.
pub fn place_month_row<'a>(mut spans: Vec<SpanItem<'a>>, singles: &[Vec<&'a Occurrence>], rows: usize) -> MonthRow<'a> {
    // Longer ones first among those starting together, so they settle on top.
    let place = |span: &SpanItem<'a>| (span.first, Reverse(span.last - span.first), span.occurrence.remote());
    spans.sort_by(|a, b| place(a).cmp(&place(b)));
    let Some(more_row) = rows.checked_sub(1) else { return MonthRow::default() };
    let mut layout = MonthRow { more_row, ..MonthRow::default() };
    // Each bar's piece running on from the day before, as its place in `layout.bars`.
    let mut running: Vec<Option<usize>> = vec![None; spans.len()];
    for (column, singles) in singles.iter().enumerate() {
        let on_day = |span: &SpanItem| (span.first..=span.last).contains(&column);
        let events = spans.iter().filter(|span| on_day(span)).count() + singles.len();
        let limit = if events > rows { more_row } else { rows };
        if events > limit {
            layout.hidden.insert(column, events - limit);
        }
        let mut taken = vec![false; limit];
        for (span, piece) in spans.iter().zip(&mut running) {
            *piece = piece.filter(|&piece| on_day(span) && layout.bars[piece].row < limit);
            if let Some(piece) = *piece {
                let bar = &mut layout.bars[piece];
                bar.last = column;
                bar.continues.after = column < span.last || span.continues.after;
                taken[bar.row] = true;
            }
        }
        let mut free = (0..limit).filter(|&row| !taken[row]);
        for (span, piece) in spans.iter().zip(&mut running).filter(|(span, piece)| piece.is_none() && on_day(span)) {
            let Some(row) = free.next() else { break };
            *piece = Some(layout.bars.len());
            layout.bars.push(Bar {
                occurrence: span.occurrence,
                first: column,
                last: column,
                row,
                continues: Continues {
                    before: column > span.first || span.continues.before,
                    after: column < span.last || span.continues.after,
                },
            });
        }
        let lines = singles.iter().zip(free).map(|(&occurrence, row)| Chip { occurrence, column, row });
        layout.chips.extend(lines);
    }
    layout
}

#[cfg(test)]
mod tests;
