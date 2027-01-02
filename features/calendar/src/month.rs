//! The month view: weeks under the days of the week, six in sight, which go on without end as they
//! are scrolled ([`Strip`]), each day with its number and as many of its events as its height has
//! room for, the rest behind "N more", which lists the day beside the month. The month halfway down
//! is the one the page is of, the days either side of it stepping back. Events over several days run
//! as bars across them, single-day ones as lines in their day.
//!
//! An event the person may change moves to another day by dragging it, across the week and down the
//! month, keeping its time of day, the weeks scrolling on under one held at their edge; with ⌥ held,
//! a copy of it does. A press on a day's empty room places a new event of that whole day, in the
//! quick editor hanging from it, and a drag across the days draws one over every day it crosses.

use std::rc::Rc;

use jiff::civil::Date;
use jiff::tz::TimeZone;
use ore_calendar::describe::weekday_name;
use ore_calendar::event::EventId;
use ore_calendar::grid::{counted_week, week_count, week_number};
use ore_calendar::layout::{MonthRow, days_of, is_spanning, place_month_row, span_items};
use ore_calendar::occurrence::Occurrence;
use ore_calendar::time::EventTime;
use ore_ui::{Scheme, space};
use rune::{DragAutoScroll, El, Tx, col, el, memo, row, text};

use crate::chips::LANE;
use crate::day::{DAY_NUMBER, month_day_number};
use crate::dragging::{self, Grip, Spot};
use crate::drawn::Drawn;
use crate::header::{scroll_page, show_on};
use crate::lanes::{self, Lanes, places};
use crate::page::{WEEKS_IN_SIGHT, days_from};
use crate::pen::Pen;
use crate::place::Place;
use crate::strip::Strip;
use crate::{CalendarHalf, CalendarHost, Kind, Page, when};

/// The page's key, and that of the weeks' viewport in it, which they are scrolled by.
const MONTH: &str = "month";
const WEEKS: &str = "month-weeks";
/// How tall the days of the week over the month's columns are, at least: what the weeks leave of the
/// page, each a whole number of points tall so none is blurred as they scroll, is theirs too.
const WEEKDAYS: f32 = space::XL;
/// Above a day's events: its number, and the room around it.
const NUMBERED: f32 = DAY_NUMBER + 2.0 * space::XS;
/// The line under a week. The last week in sight has its just past the page's edge.
const LINE: f32 = 0.5;
/// The page as large as it usually is, before it is first laid out.
const USUAL_PAGE: [f32; 2] = [130.0 * space::GRID, 100.0 * space::GRID];
/// How strongly the ground of a day of the months either side steps back, its number being quieter
/// too.
const OTHER_MONTH_GROUND: f32 = 0.02;

/// How tall a week is on a page `height` points tall.
fn week_height(height: f32) -> f32 {
    ((height - WEEKDAYS + LINE) / WEEKS_IN_SIGHT as f32).floor().max(1.0)
}

/// How tall a week was last laid out, or usually is before then.
fn seen_week_height(half: &CalendarHalf) -> f32 {
    half.seen.weeks.get().map_or(week_height(USUAL_PAGE[1]), |[_, _, _, height]| height / WEEKS_IN_SIGHT as f32)
}

/// How many lanes of events a week `height` points tall has room for under its days' numbers.
fn lanes_fitting(height: f32) -> usize {
    ((height - NUMBERED) / LANE).floor().max(0.0) as usize
}

/// The weeks, each `height` tall, those of `page` in sight.
fn strip(page: &Page, height: f32) -> Strip {
    let first = page.weeks().first;
    let top = week_count(page.first(), first);
    let made = format!("weeks-from-{}", weekday_name(first));
    Strip { key: WEEKS, made, height, in_sight: WEEKS_IN_SIGHT, top, opening: top }
}

/// Glides to where the page is, once it moved by itself.
pub(crate) fn glide<H: CalendarHost>(host: &H, tx: &mut Tx) {
    let half = host.calendar_half();
    strip(half.browsing().page(), seen_week_height(half)).glide(&half.seen.top_week, tx);
}

/// The month page.
pub(crate) fn view<H: CalendarHost>(host: &H, drawn: &Drawn, scheme: &Scheme) -> El {
    let half = host.calendar_half();
    let page = half.browsing().page();
    let first = page.weeks().first;
    let [width, page_height] = rune::memo::layout_size(MONTH).unwrap_or(USUAL_PAGE);
    let height = week_height(page_height);
    let month = Month {
        lanes: lanes_fitting(height),
        day_width: width / 7.0,
        ghost: half.ghost(drawn, host.calendars()),
        scheme: scheme.clone(),
    };
    half.keep_weeks_near(page);
    let weeks = strip(page, height).view(
        Rc::clone(&half.seen.top_week),
        move |week| week_key(counted_week(week, first)),
        move |host: &H, week| month.week(host, &days_from(counted_week(week, first), 1)),
        move |host: &mut H, top| {
            scroll_page(host, counted_week(top, first), counted_week(top + WEEKS_IN_SIGHT / 2, first))
        },
    );
    // What is carried to the weeks' edge scrolls them on; a press there doesn't.
    let scrolls_on = DragAutoScroll::default().on_pointer_drag(half.dragging.is_carrying());
    let seen = Rc::clone(&half.seen);
    let weeks = weeks
        .scroll_drag_auto_scroll(scrolls_on)
        .on_layout_any(move |[x, y, width, height], _: &mut Tx| seen.weeks.set(Some([x, y, width, height + LINE])));
    let left = page_height + LINE - WEEKS_IN_SIGHT as f32 * height;
    let weekdays = weekdays(&page.days()[..7], scheme).h(left.max(WEEKDAYS));
    col().key(MONTH).w_full().h_full().min_h(0.0).child(weekdays).child(weeks)
}

/// Where the first week of `page` lies, in window points: the weeks in sight are laid out over `weeks`
/// together, scrolled to `top`, the number of the week there and how far it is scrolled past.
pub(crate) fn first_row([x, y, width, height]: [f32; 4], top: f32, page: &Page) -> [f32; 4] {
    let height = height / WEEKS_IN_SIGHT as f32;
    let past = top - week_count(page.first(), page.weeks().first) as f32;
    [x, y - past * height, width, height]
}

/// Where the weeks in sight draw event `id` of `drawn`, the page's, first: None where they draw none
/// of it, as on a crowded day that folds it away.
pub(crate) fn place(half: &CalendarHalf, drawn: &Drawn, id: &EventId) -> Option<Place> {
    let (page, zone) = (half.browsing().page(), half.zone());
    let (first, last) = days_of(&drawn.find(id)?.time, zone);
    let lanes = lanes_fitting(seen_week_height(half));
    let weeks = page.days().chunks(7).enumerate();
    let mut weeks = weeks.filter(|(_, week)| week.iter().any(|day| (first..=last).contains(day)));
    weeks.find_map(|(n, week)| {
        let layout = lay_out(drawn, n * 7, week, lanes, zone);
        places(&layout, week).find(|(event, _)| event == id).map(|(_, place)| place)
    })
}

/// Where the weeks in sight lift the ghost of an event at `time` first: None where they don't.
pub(crate) fn ghost_place(half: &CalendarHalf, time: &EventTime) -> Option<Place> {
    let weeks = half.browsing().page().days().chunks(7);
    weeks.into_iter().find_map(|week| lanes::ghost_place(&week[0].to_string(), week, time, half.zone()))
}

/// The key of the week starting on `first`.
fn week_key(first: Date) -> String {
    format!("week-{first}")
}

/// The short names of the days of the week, over their columns.
fn weekdays(week: &[Date], scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let mut names = row().w_full().border_sides([0.0, 0.0, LINE, 0.0], k.c.border_muted).a11y_hidden();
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

/// The events of `week`, whose first day is at `place` among those of `drawn`, in the `lanes` it has
/// room for: bars across its days, and the events of each single day as lines in the one they
/// start on.
fn lay_out<'a>(drawn: &'a Drawn, place: usize, week: &[Date], lanes: usize, zone: &TimeZone) -> MonthRow<'a> {
    let singles: Vec<Vec<&Occurrence>> = (place..)
        .zip(week)
        .map(|(place, &day)| {
            let line = |occurrence: &&Occurrence| {
                !is_spanning(&occurrence.time, zone) && days_of(&occurrence.time, zone).0 == day
            };
            drawn.of_day(place).filter(line).collect()
        })
        .collect();
    place_month_row(span_items(drawn.spanning(), week, zone), &singles, lanes)
}

/// How the weeks are drawn: how many lanes of events each day has room for, how wide it is, and the
/// event a drag would land, wherever it lands.
struct Month {
    lanes: usize,
    day_width: f32,
    ghost: Option<Occurrence>,
    scheme: Scheme,
}

impl Month {
    /// The week of the days `week`, kept drawn until what it is drawn by changes, and over it the event
    /// a drag would land on it.
    fn week<H: CalendarHost>(&self, host: &H, week: &[Date]) -> El {
        let pen = Pen::new(host, &self.scheme);
        let choices = host.calendar_choices();
        let browsing = pen.half.browsing();
        let (shown_month, today) = (browsing.anchor().first_of_month(), browsing.today());
        let drawn = pen.half.week(pen.store, week, choices.declined);
        let lanes = Lanes {
            pen: &pen,
            name: week[0].to_string(),
            days: week,
            top: NUMBERED,
            count: self.lanes,
            line_width: Some(self.day_width),
            more: |hidden| format!("{hidden} more"),
            show_more: |host: &mut H, day| host.calendar_half_mut().browsing_mut().list_day(day),
        };
        let layout = || lay_out(&drawn, 0, week, self.lanes, pen.zone);
        let cells: Vec<Cell> = (0..)
            .zip(week)
            .map(|(column, &day)| Cell {
                day,
                today: day == today,
                in_month: day.first_of_month() == shown_month,
                week: week_number(week).filter(|_| column == 0 && choices.week_numbers),
                edge: column + 1 < week.len(),
                draws: pen.store.default_calendar().is_some(),
            })
            .collect();
        let drawn_by = (pen.draws(drawn.events()), &cells, self.lanes, self.day_width.to_bits());
        let drawn_week = memo(format!("{}-drawn", week_key(week[0])), drawn_by, || {
            let days = row().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));
            let days = days.children(cells.iter().map(|cell| day_cell::<H>(cell, &self.scheme)));
            el().w_full().h_full().child(days).child(lanes.events(&layout()))
        });
        el().w_full()
            .border_sides([0.0, 0.0, LINE, 0.0], self.scheme.kit.c.border_muted)
            .child(drawn_week)
            .children(self.ghost.as_ref().and_then(|ghost| lanes.ghost(ghost, layout)))
    }
}

/// A day of the month's page, as its cell draws it.
#[derive(Hash)]
struct Cell {
    day: Date,
    today: bool,
    /// Of the month the page is of, not one either side.
    in_month: bool,
    /// The week's number, by its first day while the person shows those.
    week: Option<i8>,
    /// A line on its right, before the next day.
    edge: bool,
    /// New events may be drawn on it: there is a calendar to put them on.
    draws: bool,
}

/// A day of the week: its number, which shows the day on its own, and the week's number by the
/// first when the person shows those. A press on the rest of it lets go of the event picked and,
/// where it `draws`, places a new event of the day, and a drag draws one across the days.
fn day_cell<H: CalendarHost>(cell: &Cell, scheme: &Scheme) -> El {
    let &Cell { day, today, in_month, week, edge, draws } = cell;
    let k = &scheme.kit;
    let number = k
        .interactive(month_day_number(day, today, in_month, scheme))
        .key(format!("day-{day}"))
        .mx(space::XS)
        .my(space::XS)
        .role("button")
        .label(when::spoken_day(day, today))
        .help(format!("Show {}", when::weekday_and_date(day)))
        .on_press(move |host: &mut H| show_on(host, Kind::Day, day));
    let head = match week {
        Some(week) => row()
            .w_full()
            .center_y()
            .child(number)
            .child(text(format!("W{week}")).font(k.ty.small).color(k.c.text_faint).label(format!("Week {week}"))),
        None => number.self_start(),
    };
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
