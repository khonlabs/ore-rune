//! The month view: the month's whole weeks under the days of the week, each day with its number
//! and as many of its events as its height has room for, the rest behind "N more", which lists the
//! day beside the month. Events over several days run as bars across them, single-day ones as
//! lines in their day.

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
use crate::drawn::Drawn;
use crate::header::show;
use crate::look::Look;
use crate::{CalendarHost, Kind, when};

/// The days of the week over the month's columns.
const WEEKDAYS: f32 = space::XL;
/// Above a day's events: its number, and the room around it.
const NUMBERED: f32 = DAY_NUMBER + 2.0 * space::XS;
/// A week as tall as one usually is, before the month is first laid out.
const USUAL_WEEK: f32 = 15.0 * space::GRID;
/// How strongly the days of the months either side step back: their numbers, and their ground.
const OTHER_MONTH: f32 = 0.4;
const OTHER_MONTH_GROUND: f32 = 0.02;

/// The month page.
pub(crate) fn view<H: CalendarHost>(host: &H, drawn: &Drawn, scheme: &Scheme) -> El {
    let half = host.calendar_half();
    let page = half.browsing().page();
    let weeks: Vec<&[Date]> = page.days().chunks(7).collect();
    let rows = rows_fitting(half.seen.week_height.get().unwrap_or(USUAL_WEEK));
    let mut grid = col().key("month-weeks").w_full().grow(1.0).min_h(0.0);
    for (index, week) in weeks.iter().enumerate() {
        let shape = WeekShape { first: index * 7, rows, last: index + 1 == weeks.len() };
        let mut drawn_week = week_row(host, drawn, week, shape, scheme);
        if index == 0 {
            // The weeks share the month's height alike: the first says how tall they are.
            let seen = half.seen.clone();
            drawn_week = drawn_week.on_layout_any(move |[_, _, _, height], _: &mut Tx| {
                seen.week_height.set(Some(height));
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

/// Where a week stands in the month.
#[derive(Clone, Copy)]
struct WeekShape {
    /// The place of its first day on the page.
    first: usize,
    /// How many lanes of events its days have room for.
    rows: usize,
    /// It is the month's last week, with no line under it.
    last: bool,
}

/// One week: its days with their numbers, and over them its events laid out by
/// [`place_month_row`].
fn week_row<H: CalendarHost>(host: &H, drawn: &Drawn, week: &[Date], shape: WeekShape, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let half = host.calendar_half();
    let browsing = half.browsing();
    let (month, today) = (browsing.anchor().month(), browsing.today());
    let numbered_week = host.calendar_choices().week_numbers.then(|| week_number(week)).flatten();
    let mut days = row().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));
    for (column, day) in week.iter().enumerate() {
        let number = if column == 0 { numbered_week } else { None };
        let edge = column + 1 < week.len();
        days = days.child(day_cell::<H>(*day, *day == today, day.month() == month, number, edge, scheme));
    }
    let mut area = el()
        .key(format!("week-{}", week[0]))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .border_sides([0.0, 0.0, if shape.last { 0.0 } else { 0.5 }, 0.0], k.c.border_muted)
        .child(days);
    let (layout, by_id) = lay_out(drawn, week, shape, half.zone());
    let top = |row: usize| NUMBERED + row as f32 * LANE;
    let look = |occurrence: &Occurrence| {
        let picked = browsing.picked() == Some(&occurrence.id());
        Look::new(occurrence, host.calendars(), half.zone(), half.now(), picked, k.dark)
    };
    for bar in &layout.bars {
        let Some(occurrence) = by_id.get(&bar.id) else { continue };
        let continues = Continues { before: bar.continues_before, after: bar.continues_after };
        let chip = chips::bar::<H>(occurrence, &look(occurrence), continues, half.zone(), scheme);
        let columns = [bar.first, bar.last + 1 - bar.first, week.len()];
        area = area.child(across(event_key(&bar.id, week[bar.first]), columns, top(bar.row), chip));
    }
    for line in &layout.chips {
        let Some(occurrence) = by_id.get(&line.id) else { continue };
        let chip = chips::line::<H>(occurrence, &look(occurrence), half.zone(), scheme);
        let key = event_key(&line.id, week[line.column]);
        area = area.child(across(key, [line.column, 1, week.len()], top(line.row), chip));
    }
    for (&column, &hidden) in &layout.hidden {
        let (day, count) = (week[column], more::<H>(hidden, week[column], scheme));
        area = area.child(across(format!("more-{day}"), [column, 1, week.len()], top(layout.more_row), count));
    }
    area
}

/// The week's events placed: bars across its days, then each day's own events, those starting on
/// it, in the order the day lists them. With them, each event by its id.
fn lay_out<'a>(
    drawn: &'a Drawn,
    week: &[Date],
    shape: WeekShape,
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
    (place_month_row(spans, &continuing, &singles, shape.rows), by_id)
}

/// A day of the week: its number, which shows the day on its own, and the week's number by the
/// first when the person shows those. A press on the rest of it lets go of the event picked.
fn day_cell<H: CalendarHost>(
    day: Date,
    today: bool,
    in_month: bool,
    week: Option<i8>,
    edge: bool,
    scheme: &Scheme,
) -> El {
    let k = &scheme.kit;
    let number = row()
        .key(format!("day-{day}"))
        .radius(DAY_NUMBER / 2.0)
        .role("button")
        .label(when::weekday_and_date(day))
        .help(format!("Show {}", when::weekday_and_date(day)))
        .child(month_day_number(day, today, scheme))
        .opacity(if in_month { 1.0 } else { OTHER_MONTH });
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
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .border_sides([0.0, if edge { 0.5 } else { 0.0 }, 0.0, 0.0], k.c.border_muted)
        .child(head)
        .on_press(|host: &mut H| host.calendar_half_mut().browsing_mut().pick(None));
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

/// The key of event `id` as the month draws it from `day`: a bar across weeks is drawn once in
/// each.
pub(crate) fn event_key(id: &EventId, day: Date) -> String {
    format!("{}-on-{day}", when::event_key(id))
}

#[cfg(test)]
mod tests;
