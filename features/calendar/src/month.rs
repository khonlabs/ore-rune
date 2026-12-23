//! The month view: the month's whole weeks under the days of the week, each day with its number
//! and as many of its events as its height has room for, the rest behind "N more", which lists the
//! day beside the month. Events over several days run as bars across them, single-day ones as
//! lines in their day. An event the person may change moves to another day by dragging it, across
//! the week and down the month, keeping its time of day; with ⌥ held, a copy of it does. A press
//! on a day's empty room places a new event of that whole day, in the quick editor hanging from
//! it, and a drag across the days draws one over every day it crosses.

use std::collections::HashMap;

use jiff::civil::Date;
use jiff::tz::TimeZone;
use ore_calendar::event::EventId;
use ore_calendar::grid::week_number;
use ore_calendar::layout::{MonthRow, days_of, place_month_row, span_items};
use ore_calendar::occurrence::Occurrence;
use ore_ui::{Scheme, space};
use rune::{El, Tx, col, el, row, text};

use crate::chips::{self, BAR, Continues, LANE, across};
use crate::day::{DAY_NUMBER, month_day_number};
use crate::details::Hang;
use crate::dragging::{self, Grip, Scale, Spot};
use crate::drawn::Drawn;
use crate::header::show;
use crate::look::{Look, faded_before};
use crate::{CalendarHost, Kind, actions, when};

/// The days of the week over the month's columns.
const WEEKDAYS: f32 = space::XL;
/// Above a day's events: its number, and the room around it.
const NUMBERED: f32 = DAY_NUMBER + 2.0 * space::XS;
/// A week as large as one usually is, before the month is first laid out.
const USUAL_WEEK: [f32; 2] = [140.0 * space::GRID, 15.0 * space::GRID];
/// How strongly the ground of a day of the months either side steps back, its number being quieter
/// too.
const OTHER_MONTH_GROUND: f32 = 0.02;

/// The month page.
pub(crate) fn view<H: CalendarHost>(host: &H, drawn: &Drawn, scheme: &Scheme) -> El {
    let half = host.calendar_half();
    let page = half.browsing().page();
    let weeks: Vec<&[Date]> = page.days().chunks(7).collect();
    let [width, height] = half.seen.week_size.get().unwrap_or(USUAL_WEEK);
    let rows = rows_fitting(height);
    let month = Month {
        rows,
        day_width: width / 7.0,
        drag: Scale { day: width / 7.0, week: height, hour: 0.0 },
        ghost: half.ghost(drawn, host.calendars()),
        scheme,
    };
    let mut grid = col().key("month-weeks").w_full().grow(1.0).min_h(0.0);
    for (index, week) in weeks.iter().enumerate() {
        let shape = WeekShape { first: index * 7, last: index + 1 == weeks.len() };
        let mut drawn_week = week_row(host, drawn, week, shape, &month);
        if index == 0 {
            // The weeks share the month alike: the first says how large they are.
            let seen = half.seen.clone();
            drawn_week = drawn_week.on_layout_any(move |[_, _, width, height], _: &mut Tx| {
                seen.week_size.set(Some([width, height]));
            });
        }
        grid = grid.child(drawn_week);
    }
    let mut month = col().key("month").w_full().h_full().min_h(0.0);
    if let Some(first) = weeks.first() {
        month = month.child(weekdays(first, scheme));
    }
    month.child(grid)
}

/// How many lanes of events a week `height` points tall has room for under its days' numbers.
fn rows_fitting(height: f32) -> usize {
    ((height - NUMBERED) / LANE).floor().max(0.0) as usize
}

/// The short names of the days of the week, over their columns.
fn weekdays(week: &[Date], scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let mut names = row().w_full().h(WEEKDAYS).border_sides([0.0, 0.0, 0.5, 0.0], k.c.border_muted).a11y_hidden();
    for day in week {
        names = names.child(
            row()
                .grow(1.0)
                .min_w(0.0)
                .center()
                .child(text(when::short_weekday(*day)).font(k.ty.small).color(k.c.text_muted)),
        );
    }
    names
}

/// How the month's weeks are drawn: how many lanes of events each day has room for, how wide it is,
/// how a drag across them is measured, and the event a drag would land, wherever it lands.
struct Month<'a> {
    rows: usize,
    day_width: f32,
    drag: Scale,
    ghost: Option<Occurrence>,
    scheme: &'a Scheme,
}

/// Where a week stands in the month.
#[derive(Clone, Copy)]
struct WeekShape {
    /// The place of its first day on the page.
    first: usize,
    /// It is the month's last week, with no line under it.
    last: bool,
}

/// One week: its days with their numbers, and over them its events laid out by
/// [`place_month_row`], and the event a drag would land on them.
fn week_row<H: CalendarHost>(host: &H, drawn: &Drawn, week: &[Date], shape: WeekShape, month: &Month) -> El {
    let scheme = month.scheme;
    let k = &scheme.kit;
    let half = host.calendar_half();
    let browsing = half.browsing();
    let (shown_month, today) = (browsing.anchor().month(), browsing.today());
    let numbered_week = host.calendar_choices().week_numbers.then(|| week_number(week)).flatten();
    let draws = host.calendars().default_calendar().is_some().then_some(month.drag);
    let mut days = row().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));
    for (column, day) in week.iter().enumerate() {
        let number = if column == 0 { numbered_week } else { None };
        let edge = column + 1 < week.len();
        let cell = Cell { day: *day, today: *day == today, in_month: day.month() == shown_month, week: number, edge };
        days = days.child(day_cell::<H>(cell, draws, scheme));
    }
    let mut area = el()
        .key(format!("week-{}", week[0]))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .border_sides([0.0, 0.0, if shape.last { 0.0 } else { 0.5 }, 0.0], k.c.border_muted)
        .child(days);
    let (zone, store) = (half.zone(), host.calendars());
    let (layout, by_id) = lay_out(drawn, week, shape, month.rows, zone);
    let top = |row: usize| NUMBERED + row as f32 * LANE;
    let look =
        |occurrence: &Occurrence, picked: bool| Look::new(occurrence, store, zone, faded_before(host), picked, scheme);
    // Moved by dragging, while the person may; faint while dragged.
    let movable = |mut chip: El, occurrence: &Occurrence| {
        let id = occurrence.id();
        if half.dragging.holds(&id) {
            chip = dragging::held(chip);
        }
        if actions::may_move(occurrence, store) {
            chip = dragging::movable::<H>(chip, month.drag, id, actions::may_copy(occurrence, store));
        }
        chip
    };
    for bar in &layout.bars {
        let Some(occurrence) = by_id.get(&bar.id) else { continue };
        let continues = Continues { before: bar.continues_before, after: bar.continues_after };
        let picked = browsing.picked() == Some(&bar.id);
        let chip =
            movable(chips::bar::<H>(occurrence, &look(occurrence, picked), continues, store, zone, scheme), occurrence);
        let columns = [bar.first, bar.last + 1 - bar.first, week.len()];
        let key = when::event_key_on(&bar.id, week[bar.first]);
        half.drew(&bar.id, &key, Hang::Under);
        area = area.child(across(key, columns, top(bar.row), chip));
    }
    for line in &layout.chips {
        let Some(occurrence) = by_id.get(&line.id) else { continue };
        let picked = browsing.picked() == Some(&line.id);
        let look = look(occurrence, picked);
        let chip = movable(chips::line::<H>(occurrence, &look, month.day_width, store, zone, scheme), occurrence);
        let key = when::event_key_on(&line.id, week[line.column]);
        half.drew(&line.id, &key, Hang::Beside);
        area = area.child(across(key, [line.column, 1, week.len()], top(line.row), chip));
    }
    for (&column, &hidden) in &layout.hidden {
        let (day, count) = (week[column], more::<H>(hidden, week[column], scheme));
        area = area.child(across(format!("more-{day}"), [column, 1, week.len()], top(layout.more_row), count));
    }
    // Over the first row free on its days, else over "N more".
    if let Some(ghost) = &month.ghost
        && let Some((columns, shape)) = ghost_shape(ghost, &look(ghost, true), week, zone, month)
    {
        let [first, count, _] = columns;
        let row = layout.free_row(first, first + count - 1, month.rows, &ghost.id()).unwrap_or(layout.more_row);
        let key = format!("lifted-{}", week[0]);
        half.drew_ghost(&key, if columns[1] > 1 || ghost.time.is_all_day() { Hang::Under } else { Hang::Beside });
        area = area.child(across(key, columns, top(row), chips::lifted(shape, k)));
    }
    area
}

/// What a drag would land in `week`, looking `look`: a bar over its days there, or a line on the
/// day it starts; and the columns it covers. None when it is in another week.
fn ghost_shape(
    ghost: &Occurrence,
    look: &Look,
    week: &[Date],
    zone: &TimeZone,
    month: &Month,
) -> Option<([usize; 3], El)> {
    let scheme = month.scheme;
    if let Some(span) = span_items(std::slice::from_ref(ghost), week, zone).first() {
        let (first, last) = days_of(&ghost.time, zone);
        let continues = Continues { before: first < week[span.first], after: last > week[span.last] };
        let columns = [span.first, span.last + 1 - span.first, week.len()];
        return Some((columns, chips::bar_shape(ghost, look, continues, zone, scheme)));
    }
    let column = week.iter().position(|day| *day == days_of(&ghost.time, zone).0)?;
    Some(([column, 1, week.len()], chips::line_shape(ghost, look, month.day_width, zone, scheme)))
}

/// The week's events placed: bars across its days, then each day's own events, those starting on
/// it, in the order the day lists them. With them, each event by its id.
fn lay_out<'a>(
    drawn: &'a Drawn,
    week: &[Date],
    shape: WeekShape,
    rows: usize,
    zone: &TimeZone,
) -> (MonthRow, HashMap<EventId, &'a Occurrence>) {
    let (first, last) = (week[0], week[week.len() - 1]);
    let spans = span_items(&drawn.spanning, week, zone);
    let mut by_id: HashMap<EventId, &Occurrence> = HashMap::new();
    let mut continuing = HashMap::new();
    for occurrence in &drawn.spanning {
        let id = occurrence.id();
        if spans.iter().any(|span| span.id == id) {
            let (from, to) = days_of(&occurrence.time, zone);
            continuing.insert(id.clone(), (from < first, to > last));
            by_id.insert(id, occurrence);
        }
    }
    let mut singles = Vec::with_capacity(week.len());
    for (column, day) in week.iter().enumerate() {
        let starting =
            drawn.timed[shape.first + column].iter().filter(|occurrence| days_of(&occurrence.time, zone).0 == *day);
        let ids: Vec<EventId> = starting
            .map(|occurrence| {
                by_id.insert(occurrence.id(), occurrence);
                occurrence.id()
            })
            .collect();
        singles.push(ids);
    }
    (place_month_row(spans, &continuing, &singles, rows), by_id)
}

/// A day of the month's page, as its cell draws it.
struct Cell {
    day: Date,
    today: bool,
    /// Of the month shown, not one either side.
    in_month: bool,
    /// The week's number, by its first day while the person shows those.
    week: Option<i8>,
    /// A line on its right, before the next day.
    edge: bool,
}

/// A day of the week: its number, which shows the day on its own, and the week's number by the
/// first when the person shows those. A press on the rest of it lets go of the event picked and,
/// where `draws` measures a drag across the month, places a new event of the day, and a drag draws
/// one across the days.
fn day_cell<H: CalendarHost>(cell: Cell, draws: Option<Scale>, scheme: &Scheme) -> El {
    let Cell { day, today, in_month, week, edge } = cell;
    let k = &scheme.kit;
    let number = row()
        .key(format!("day-{day}"))
        .radius(DAY_NUMBER / 2.0)
        .role("button")
        .label(when::spoken_day(day, today))
        .help(format!("Show {}", when::weekday_and_date(day)))
        .child(month_day_number(day, today, in_month, scheme));
    let number = k.interactive(number).on_press(move |host: &mut H| {
        show(host, Kind::Day);
        host.calendar_half_mut().browsing_mut().go_to(day);
    });
    let mut head = row().w_full().h(NUMBERED).px(space::XS).gap(space::XS).center_y().child(number);
    if let Some(week) = week {
        head =
            head.child(text(format!("W{week}")).font(k.ty.small).color(k.c.text_faint).label(format!("Week {week}")));
    }
    let mut cell = col()
        .key(format!("cell-{day}"))
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .border_sides([0.0, if edge { 0.5 } else { 0.0 }, 0.0, 0.0], k.c.border_muted)
        .child(head);
    cell = match draws {
        Some(scale) => dragging::draggable::<H>(cell, scale, move |_| Grip::Empty(Spot::Day(day))),
        None => cell.on_press(|host: &mut H| host.calendar_half_mut().browsing_mut().pick(None)),
    };
    if !in_month {
        cell = cell.fill(k.c.text_base.alpha(OTHER_MONTH_GROUND));
    }
    cell
}

/// "N more": the events a crowded day has no room for, which lists the day beside the month.
fn more<H: CalendarHost>(hidden: usize, day: Date, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let count = row()
        .w_full()
        .h(BAR)
        .px(space::XS)
        .center_y()
        .role("button")
        .label(format!("{hidden} more on {}", when::weekday_and_date(day)))
        .child(text(format!("{hidden} more")).font(k.ty.small_medium).color(k.c.text_muted));
    k.interactive(count)
        .radius(k.radius.sm)
        .on_press(move |host: &mut H| host.calendar_half_mut().browsing_mut().list_day(day))
}

#[cfg(test)]
mod tests;
