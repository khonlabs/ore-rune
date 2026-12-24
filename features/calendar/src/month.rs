//! The month view: the month's whole weeks under the days of the week, each day with its number
//! and as many of its events as its height has room for, the rest behind "N more", which lists the
//! day beside the month. Events over several days run as bars across them, single-day ones as
//! lines in their day. An event the person may change moves to another day by dragging it, across
//! the week and down the month, keeping its time of day; with ⌥ held, a copy of it does. A press
//! on a day's empty room places a new event of that whole day, in the quick editor hanging from
//! it, and a drag across the days draws one over every day it crosses.

use jiff::civil::Date;
use jiff::tz::TimeZone;
use ore_calendar::grid::week_number;
use ore_calendar::layout::{days_of, is_spanning, place_month_row, span_items};
use ore_calendar::occurrence::Occurrence;
use ore_ui::{Scheme, space};
use rune::{El, Tx, col, el, row, text};

use crate::chips::LANE;
use crate::day::{DAY_NUMBER, month_day_number};
use crate::dragging::{self, Grip, Spot};
use crate::drawn::Drawn;
use crate::header::show_on;
use crate::lanes::Lanes;
use crate::pen::Pen;
use crate::{CalendarHost, Kind, when};

/// The days of the week over the month's columns.
const WEEKDAYS: f32 = space::XL;
/// Above a day's events: its number, and the room around it.
const NUMBERED: f32 = DAY_NUMBER + 2.0 * space::XS;
/// Where a week as large as one usually is lies, before the month is first laid out.
const USUAL_WEEK: [f32; 4] = [0.0, 0.0, 140.0 * space::GRID, 15.0 * space::GRID];
/// How strongly the ground of a day of the months either side steps back, its number being quieter
/// too.
const OTHER_MONTH_GROUND: f32 = 0.02;

/// The month page.
pub(crate) fn view<H: CalendarHost>(host: &H, drawn: &Drawn, scheme: &Scheme) -> El {
    let half = host.calendar_half();
    let weeks: Vec<&[Date]> = half.browsing().page().days().chunks(7).collect();
    let [_, _, width, height] = half.seen.first_week.get().unwrap_or(USUAL_WEEK);
    let month = Month {
        pen: Pen::new(host, scheme),
        rows: rows_fitting(height),
        day_width: width / 7.0,
        ghost: half.ghost(drawn, host.calendars()),
    };
    let mut grid = col().key("month-weeks").w_full().grow(1.0).min_h(0.0);
    for (index, week) in weeks.iter().enumerate() {
        let singles: Vec<Vec<&Occurrence>> = week
            .iter()
            .enumerate()
            .map(|(column, &day)| starting(drawn, index * 7 + column, day, half.zone()).collect())
            .collect();
        let mut drawn_week = week_row(&month, drawn, week, &singles, index + 1 == weeks.len());
        if index == 0 {
            // The weeks share the month alike: the first says how large they are.
            let seen = half.seen.clone();
            drawn_week = drawn_week.on_layout_any(move |rect, _: &mut Tx| seen.first_week.set(Some(rect)));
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
/// and the event a drag would land, wherever it lands.
struct Month<'a, H> {
    pen: Pen<'a, H>,
    rows: usize,
    day_width: f32,
    ghost: Option<Occurrence>,
}

/// The events of `day`, at `place` on the page, that are lines in it: those of its own hours, starting
/// on it.
fn starting<'a>(drawn: &'a Drawn, place: usize, day: Date, zone: &TimeZone) -> impl Iterator<Item = &'a Occurrence> {
    drawn
        .of_day(place)
        .filter(move |occurrence| !is_spanning(&occurrence.time, zone) && days_of(&occurrence.time, zone).0 == day)
}

/// One week: its days with their numbers, and over them its bars, the events of each single day in
/// `singles`, and the event a drag would land on them. The `last` week of the month has no line
/// under it.
fn week_row<H: CalendarHost>(
    month: &Month<H>,
    drawn: &Drawn,
    week: &[Date],
    singles: &[Vec<&Occurrence>],
    last: bool,
) -> El {
    let pen = &month.pen;
    let browsing = pen.half.browsing();
    let (shown_month, today) = (browsing.anchor().month(), browsing.today());
    let numbered_week = pen.host.calendar_choices().week_numbers.then(|| week_number(week)).flatten();
    let draws = pen.store.default_calendar().is_some();
    let mut days = row().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));
    for (column, day) in week.iter().enumerate() {
        let number = if column == 0 { numbered_week } else { None };
        let edge = column + 1 < week.len();
        let cell = Cell { day: *day, today: *day == today, in_month: day.month() == shown_month, week: number, edge };
        days = days.child(day_cell::<H>(cell, draws, pen.scheme));
    }
    let area = el()
        .key(format!("week-{}", week[0]))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .border_sides([0.0, 0.0, if last { 0.0 } else { 0.5 }, 0.0], pen.scheme.kit.c.border_muted)
        .child(days);
    let layout = place_month_row(span_items(drawn.spanning(), week, pen.zone), singles, month.rows);
    let lanes = Lanes {
        pen,
        name: week[0].to_string(),
        days: week,
        top: NUMBERED,
        count: month.rows,
        line_width: Some(month.day_width),
        more: |hidden| format!("{hidden} more"),
        show_more: |host: &mut H, day| host.calendar_half_mut().browsing_mut().list_day(day),
    };
    lanes.draw(area, &layout, month.ghost.as_ref())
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
/// where it `draws`, places a new event of the day, and a drag draws one across the days.
fn day_cell<H: CalendarHost>(cell: Cell, draws: bool, scheme: &Scheme) -> El {
    let Cell { day, today, in_month, week, edge } = cell;
    let k = &scheme.kit;
    let number = row()
        .key(format!("day-{day}"))
        .radius(DAY_NUMBER / 2.0)
        .role("button")
        .label(when::spoken_day(day, today))
        .help(format!("Show {}", when::weekday_and_date(day)))
        .child(month_day_number(day, today, in_month, scheme));
    let number = k.interactive(number).on_press(move |host: &mut H| show_on(host, Kind::Day, day));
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
        true => dragging::draggable(cell, move |_: &H, _| Grip::Empty(Spot::Day(day))),
        false => cell.on_press(|host: &mut H| host.calendar_half_mut().browsing_mut().pick(None)),
    };
    if !in_month {
        cell = cell.fill(k.c.text_base.alpha(OTHER_MONTH_GROUND));
    }
    cell
}

#[cfg(test)]
mod tests;
