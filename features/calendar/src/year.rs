//! The year view: its twelve months filling the page, each day shaded by how much of it events
//! take, so the busy stretches of a year stand out, and a key under them to the shades. A press on
//! a day lists its events beside the year, a double press shows the day, and a month's name shows
//! the month.

use std::collections::BTreeMap;

use jiff::civil::Date;
use ore_calendar::grid::month_weeks;
use ore_ui::{Scheme, space};
use rune::{Color, El, TextStyle, Tx, col, el, row, text};
use rune_kit::Kit;

use crate::header::show;
use crate::page::month_and_year;
use crate::{Aside, CalendarHost, Kind, when};

/// Months across, four first as calendars lay a year out: whole divisors of twelve, so each year
/// fills its rows.
const COLUMN_CHOICES: [usize; 4] = [4, 6, 3, 2];
/// Around each month: the room between it and the months beside it, across and down.
const MONTH_ROOM: [f32; 2] = [space::MD, space::SM];
/// A month's name and its weekdays' initials, above its weeks.
const MONTH_HEADING: f32 = 5.0 * space::GRID;
/// The weeks each month is drawn with, whatever its own, so the months of a row line up.
const WEEKS: usize = 6;
/// The year as large as a page usually is, before it is first laid out.
const USUAL_PAGE: [f32; 2] = [1000.0, 700.0];
/// How strongly each step of busyness shades a day with ink, free first: no darker than leaves its
/// number, in ink too, easy to read in either appearance. Ink, not the signal colour, which marks
/// today.
const SHADES: [f32; 5] = [0.0, 0.08, 0.16, 0.26, 0.4];
/// Today's ring, and the ring of the day listed beside the year.
const RING: f32 = 2.0;
/// Between a day's circle and the next.
const DAY_GAP: f32 = 2.0;

/// The year page.
pub(crate) fn view<H: CalendarHost>(host: &H, busy: &BTreeMap<Date, u32>, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let half = host.calendar_half();
    let browsing = half.browsing();
    let layout = YearLayout::new(half.seen.year_size.get().unwrap_or(USUAL_PAGE));
    let year = browsing.anchor().year();
    let seen = half.seen.clone();
    let mut months = col()
        .key("year-months")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .on_layout_any(move |[_, _, width, height], _: &mut Tx| seen.year_size.set(Some([width, height])));
    for first in (1..=12).step_by(layout.columns) {
        let mut months_row = row().key(format!("year-row-{first}")).w_full().grow(1.0).min_h(0.0);
        for month in first..first + layout.columns as i8 {
            let Ok(month) = Date::new(year, month, 1) else { continue };
            months_row = months_row.child(month_view(host, month, busy, layout, scheme));
        }
        months = months.child(months_row);
    }
    let legend = row()
        .w_full()
        .justify_end()
        .px(space::MD)
        .py(space::SM)
        .border_sides([0.5, 0.0, 0.0, 0.0], k.c.border_muted)
        .child(legend(scheme));
    col().key("year").w_full().h_full().min_h(0.0).child(months).child(legend)
}

/// How the twelve months fit the page: as many across as make their days largest.
#[derive(Clone, Copy, Debug, PartialEq)]
struct YearLayout {
    /// Months to a row.
    columns: usize,
    /// The side of a day, which its circle and number are sized by.
    day: f32,
    /// The size of a day's number: two fifths of its side, within what reads well.
    number: f32,
}

impl YearLayout {
    /// The layout of a page `[width, height]` points large.
    fn new([width, height]: [f32; 2]) -> Self {
        let side = |columns: usize| {
            let across = width / columns as f32 - 2.0 * MONTH_ROOM[0];
            let down = height / (12 / columns) as f32 - 2.0 * MONTH_ROOM[1] - MONTH_HEADING;
            (across / 7.0).min(down / WEEKS as f32).max(0.0)
        };
        // The first of those as large as any, so a tie keeps the usual four across.
        let columns = COLUMN_CHOICES
            .into_iter()
            .fold(COLUMN_CHOICES[0], |best, columns| if side(columns) > side(best) { columns } else { best });
        let day = side(columns);
        Self { columns, day, number: (day * 0.4).round().clamp(10.0, 20.0) }
    }
}

/// One month: its name over its weeks, under the initials of their weekdays. This month's name is
/// in the signal colour, the calendar's "now".
fn month_view<H: CalendarHost>(
    host: &H,
    month: Date,
    busy: &BTreeMap<Date, u32>,
    layout: YearLayout,
    scheme: &Scheme,
) -> El {
    let k = &scheme.kit;
    let browsing = host.calendar_half().browsing();
    let today = browsing.today();
    let this_month = (month.year(), month.month()) == (today.year(), today.month());
    let key = format!("year-month-{}", month.strftime("%Y-%m"));
    let name = row()
        .key(format!("{key}-name"))
        .px(space::XS)
        .radius(k.radius.sm)
        .role("button")
        .help(format!("Show {}", month_and_year(month)))
        .child(text(ore_calendar::describe::month_name(month.month())).font(k.ty.ui_medium).color(if this_month {
            scheme.signal
        } else {
            k.c.text_base
        }));
    let name = k.interactive(name).on_press(move |host: &mut H| {
        show(host, Kind::Month);
        host.calendar_half_mut().browsing_mut().go_to(month);
    });
    let weeks = month_weeks(month, browsing.weeks().first);
    let mut initials = row().w_full().a11y_hidden();
    for day in weeks.first().into_iter().flatten() {
        initials = initials.child(
            row()
                .grow(1.0)
                .min_w(0.0)
                .center()
                .child(text(when::narrow_weekday(*day)).font(k.ty.small).color(k.c.text_muted)),
        );
    }
    let listed = match browsing.aside() {
        Aside::Day(day) => Some(*day),
        Aside::Nothing => None,
    };
    let mut days = col().w_full().grow(1.0).min_h(0.0);
    for index in 0..WEEKS {
        let mut week = row().w_full().grow(1.0).min_h(0.0);
        for column in 0..7 {
            week = match weeks.get(index).map(|days| days[column]).filter(|day| day.month() == month.month()) {
                Some(day) => {
                    let marks = DayMarks { today: day == today, listed: listed == Some(day) };
                    let minutes = busy.get(&day).copied().unwrap_or(0);
                    week.child(day_view::<H>(day, minutes, marks, layout, scheme))
                }
                None => week.child(el().grow(1.0)),
            };
        }
        days = days.child(week);
    }
    col()
        .key(key)
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .px(MONTH_ROOM[0])
        .py(MONTH_ROOM[1])
        .gap(space::XS)
        .child(name)
        .child(initials)
        .child(days)
}

/// What a day of the year stands out by: being today, being the day listed beside the year.
#[derive(Clone, Copy)]
struct DayMarks {
    today: bool,
    listed: bool,
}

/// A day, shaded by the `minutes` its events take, today ringed in the signal colour, the day
/// listed beside the year in the text's.
fn day_view<H: CalendarHost>(day: Date, minutes: u32, marks: DayMarks, layout: YearLayout, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let side = (layout.day - DAY_GAP).max(0.0);
    let number = TextStyle { size: layout.number, line_height: 0.0, ..k.ty.ui };
    let mut circle = el()
        .size(side, side)
        .radius(side / 2.0)
        .center()
        .fill(shade(k, level(minutes)))
        .child(text(day.day().to_string()).font(number).color(k.c.text_base));
    if marks.today {
        circle = circle.border(RING, scheme.signal);
    } else if marks.listed {
        circle = circle.border(RING, k.c.text_base);
    }
    el().key(format!("year-{day}"))
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .center()
        .role("button")
        .label(format!("{}, {}", when::weekday_and_date(day), taken(minutes)))
        .help(taken(minutes))
        .child(circle)
        .on_press(move |host: &mut H| host.calendar_half_mut().browsing_mut().list_day(day))
        .on_double_press(move |host: &mut H| {
            show(host, Kind::Day);
            host.calendar_half_mut().browsing_mut().go_to(day);
        })
}

/// How busy a day is, by the `minutes` its events take: 0 when free, then 1 to 4 for up to two,
/// four and six hours, and more.
fn level(minutes: u32) -> usize {
    match minutes {
        0 => 0,
        1..120 => 1,
        120..240 => 2,
        240..360 => 3,
        _ => 4,
    }
}

/// What a day's shade says, in words: "Free", "About an hour taken", "About 3 hours taken".
fn taken(minutes: u32) -> String {
    match (minutes + 30) / 60 {
        _ if minutes == 0 => "Free".to_owned(),
        0 | 1 => "About an hour taken".to_owned(),
        hours => format!("About {hours} hours taken"),
    }
}

/// The shade of busyness `level`.
fn shade(k: &Kit, level: usize) -> Color {
    k.c.text_base.alpha(SHADES[level.min(SHADES.len() - 1)])
}

/// What the shades mean: "Free", a dot of each, "Busy".
fn legend(scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let words = |words: &str| text(words.to_owned()).font(k.ty.small).color(k.c.text_muted);
    let mut legend =
        row().key("year-legend").gap(space::XS).center_y().label("Darker days are busier").child(words("Free"));
    for level in 0..SHADES.len() {
        let mut dot = el().size(space::MD, space::MD).radius(space::SM).fill(shade(k, level));
        if level == 0 {
            dot = dot.border(1.0, k.c.border_muted);
        }
        legend = legend.child(dot);
    }
    legend.child(words("Busy"))
}

#[cfg(test)]
mod tests;
