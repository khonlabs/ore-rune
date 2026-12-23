//! Where occurrences sit on screen: timed ones in a day's column of the time grid, side by side
//! where they overlap; all-day ones, and timed ones a day or longer, as bars across days; and a
//! month view's week, bars and each day's events in rows, with what doesn't fit counted.

use std::collections::{BTreeMap, HashMap};

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Span};

use crate::event::EventId;
use crate::occurrence::Occurrence;
use crate::time::{EventTime, add_days, start_of};

/// Minutes in a day of the time grid.
pub const MINUTES_PER_DAY: i32 = 1_440;

/// An occurrence's part of one day in the time grid, in minutes of that day's clock (0 to 1,440).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GridItem {
    pub id: EventId,
    pub start: i32,
    pub end: i32,
}

/// A grid item placed: the minutes it is drawn over ([`drawn_minutes`]), its first column of
/// `columns` and how many it spans.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GridPlaced {
    pub id: EventId,
    pub start: i32,
    pub end: i32,
    pub column: usize,
    pub span: usize,
    pub columns: usize,
}

/// The parts of `occurrences` on `day` that the time grid shows: timed ones shorter than a day
/// (longer ones are bars), cut at the day's midnights in `zone`. Minutes are the clock's, so on a
/// day the clocks change the hours stay in their places.
pub fn grid_items(occurrences: &[Occurrence], day: Date, zone: &TimeZone) -> Vec<GridItem> {
    occurrences
        .iter()
        .filter_map(|occurrence| {
            let [start, end] = grid_minutes(&occurrence.time, day, zone)?;
            Some(GridItem { id: occurrence.id(), start, end })
        })
        .collect()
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
pub fn place_in_grid(mut items: Vec<GridItem>, minimum: i32) -> Vec<GridPlaced> {
    items.sort_by(|a, b| (a.start, -a.end, &a.id.event).cmp(&(b.start, -b.end, &b.id.event)));
    for item in &mut items {
        [item.start, item.end] = drawn_minutes([item.start, item.end], minimum);
    }
    let mut placed = Vec::with_capacity(items.len());
    // The items that overlap one another, directly or through others, each with its column.
    let mut cluster: Vec<(GridItem, usize)> = Vec::new();
    let mut column_ends: Vec<i32> = Vec::new();
    let mut cluster_end = i32::MIN;
    let mut close = |cluster: &mut Vec<(GridItem, usize)>, column_ends: &mut Vec<i32>| {
        let columns = column_ends.len();
        for (item, column) in cluster.iter() {
            // Widen into the columns to the right that nothing overlapping it uses.
            let blocked = |next: usize| {
                cluster.iter().any(|(other, at)| *at == next && other.start < item.end && other.end > item.start)
            };
            let span = 1 + (column + 1..columns).take_while(|&next| !blocked(next)).count();
            placed.push(GridPlaced {
                id: item.id.clone(),
                start: item.start,
                end: item.end,
                column: *column,
                span,
                columns,
            });
        }
        cluster.clear();
        column_ends.clear();
    };
    for item in items {
        if !cluster.is_empty() && item.start >= cluster_end {
            close(&mut cluster, &mut column_ends);
            cluster_end = i32::MIN;
        }
        let column = column_ends.iter().position(|&end| end <= item.start).unwrap_or(column_ends.len());
        if column == column_ends.len() {
            column_ends.push(0);
        }
        column_ends[column] = item.end;
        cluster_end = cluster_end.max(item.end);
        cluster.push((item, column));
    }
    close(&mut cluster, &mut column_ends);
    placed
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

/// A bar's days within a row of days, as column indices.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpanItem {
    pub id: EventId,
    pub first: usize,
    pub last: usize,
}

/// A bar placed in the lowest lane free on all its days.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpanPlaced {
    pub id: EventId,
    pub first: usize,
    pub last: usize,
    pub lane: usize,
}

/// The bars of `occurrences` in `days`, consecutive days that may leave out weekends, cut to them.
pub fn span_items(occurrences: &[Occurrence], days: &[Date], zone: &TimeZone) -> Vec<SpanItem> {
    occurrences
        .iter()
        .filter(|occurrence| is_spanning(&occurrence.time, zone))
        .filter_map(|occurrence| {
            let (first_day, last_day) = days_of(&occurrence.time, zone);
            let first = days.iter().position(|&day| day >= first_day)?;
            let last = days.iter().rposition(|&day| day <= last_day)?;
            (first <= last).then(|| SpanItem { id: occurrence.id(), first, last })
        })
        .collect()
}

/// Places bars in lanes, longer ones first among those starting together so they settle on top.
pub fn place_spans(mut items: Vec<SpanItem>) -> Vec<SpanPlaced> {
    items.sort_by(|a, b| {
        (a.first, std::cmp::Reverse(a.last - a.first), &a.id.event).cmp(&(
            b.first,
            std::cmp::Reverse(b.last - b.first),
            &b.id.event,
        ))
    });
    let mut lane_ends: Vec<usize> = Vec::new();
    items
        .into_iter()
        .map(|item| {
            let lane = lane_ends.iter().position(|&end| end < item.first).unwrap_or(lane_ends.len());
            match lane_ends.get_mut(lane) {
                Some(end) => *end = item.last,
                None => lane_ends.push(item.last),
            }
            SpanPlaced { id: item.id, first: item.first, last: item.last, lane }
        })
        .collect()
}

/// A visible stretch of a bar in a month's week. A bar hidden on some of its days is drawn in
/// pieces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bar {
    pub id: EventId,
    pub first: usize,
    pub last: usize,
    pub row: usize,
    /// The bar carries on before or after this piece: cut by the week, or hidden on a crowded day.
    pub continues_before: bool,
    pub continues_after: bool,
}

/// An event of a single day, a line in its day.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chip {
    pub id: EventId,
    pub column: usize,
    pub row: usize,
}

/// One week of the month view laid out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MonthRow {
    pub bars: Vec<Bar>,
    pub chips: Vec<Chip>,
    /// How many events each crowded day leaves out, by column.
    pub hidden: BTreeMap<usize, usize>,
    /// The row a crowded day's "N more" takes.
    pub more_row: usize,
}

impl MonthRow {
    /// The first of the week's `rows` that nothing but `moved` takes on any of the columns `first`
    /// to `last`: where an event carried there shows without covering another. None when every
    /// row is taken on one of them.
    pub fn free_row(&self, first: usize, last: usize, rows: usize, moved: &EventId) -> Option<usize> {
        let columns = first..=last;
        let bar_takes = |row: usize| {
            self.bars.iter().any(|bar| bar.row == row && bar.first <= last && bar.last >= first && bar.id != *moved)
        };
        let chip_takes = |row: usize| {
            self.chips.iter().any(|chip| chip.row == row && columns.contains(&chip.column) && chip.id != *moved)
        };
        let more_takes = |row: usize| row == self.more_row && self.hidden.keys().any(|column| columns.contains(column));
        (0..rows).find(|&row| !bar_takes(row) && !chip_takes(row) && !more_takes(row))
    }
}

/// Lays out one week of the month view: bars in lanes across it, then each day's other events in
/// the rows left, and "N more" in the last row of a day with more than `rows` fit.
///
/// `spans` are the week's bars ([`span_items`]), `continuing` says which run past the week's
/// edges, and `singles` holds each column's single-day events in the order the day shows them.
pub fn place_month_row(
    spans: Vec<SpanItem>,
    continuing: &HashMap<EventId, (bool, bool)>,
    singles: &[Vec<EventId>],
    rows: usize,
) -> MonthRow {
    let columns = singles.len();
    let lanes = place_spans(spans);
    let mut used: Vec<Vec<usize>> = vec![Vec::new(); columns];
    for bar in &lanes {
        for rows_used in used.iter_mut().take(bar.last + 1).skip(bar.first) {
            rows_used.push(bar.lane);
        }
    }
    let mut chips = Vec::new();
    for (column, ids) in singles.iter().enumerate() {
        let mut row = 0;
        for id in ids {
            while used[column].contains(&row) {
                row += 1;
            }
            used[column].push(row);
            chips.push(Chip { id: id.clone(), column, row });
            row += 1;
        }
    }
    // A day whose rows run past the room shows one row fewer and "N more" in the last.
    let limits: Vec<usize> = used
        .iter()
        .map(|rows_used| if rows_used.iter().all(|&row| row < rows) { rows } else { rows.saturating_sub(1) })
        .collect();
    let mut layout = MonthRow { more_row: rows.saturating_sub(1), ..MonthRow::default() };
    for (column, &limit) in limits.iter().enumerate().filter(|(_, limit)| **limit < rows) {
        layout.hidden.insert(column, used[column].iter().filter(|&&row| row >= limit).count());
    }
    layout.chips = chips.into_iter().filter(|chip| chip.row < limits[chip.column]).collect();
    for bar in lanes {
        let edges = continuing.get(&bar.id).copied().unwrap_or_default();
        let visible = |column: usize| column < columns && bar.lane < limits[column];
        let mut piece_start = None;
        for column in bar.first..=bar.last + 1 {
            let shown = column <= bar.last && visible(column);
            match (shown, piece_start) {
                (true, None) => piece_start = Some(column),
                (false, Some(start)) => {
                    layout.bars.push(Bar {
                        id: bar.id.clone(),
                        first: start,
                        last: column - 1,
                        row: bar.lane,
                        continues_before: start > bar.first || edges.0,
                        continues_after: column - 1 < bar.last || edges.1,
                    });
                    piece_start = None;
                }
                _ => {}
            }
        }
    }
    layout
}

#[cfg(test)]
mod tests;
