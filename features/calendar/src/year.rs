//! The year view: its twelve months filling the page, each as a wall calendar sets it out, six
//! weeks under its name with nothing on the days but their numbers: working days in ink, weekends
//! quieter, the days of the months either side faint, and today in the signal colour. Each day is
//! shaded by how busy it is, as Apple Calendar's year view can be, while the person chose so
//! ([`Heat`]). A press on a day lists its events beside the year, a double press shows the day
//! ([`DayPress`]), and a month's name shows the month.

use std::rc::Rc;

use jiff::civil::Date;
use ore_calendar::grid::{is_weekend, six_weeks};
use ore_ui::{Scheme, space};
use rune::time::Instant;
use rune::{El, PointerButton, PointerEvent, PointerPress, ScrollSpec, TextStyle, Tx, col, el, row, text};
use rune_kit::over;

use crate::busyness::{Counts, Heat};
use crate::day::DAY_NUMBER;
use crate::header::show;
use crate::page::month_and_year;
use crate::{Aside, CalendarHost, Kind, keep, when};

/// Months across, four first as calendars lay a year out: whole divisors of twelve, so each year
/// fills its rows, down to one under the other on a page too narrow for two.
const COLUMN_CHOICES: [usize; 5] = [4, 6, 3, 2, 1];
/// Around each month: the room between it and the months beside it, across and down.
const MONTH_ROOM: [f32; 2] = [space::MD, space::MD];
/// A month's name, large enough to head its weeks from across the page: size and line height.
const MONTH_NAME: (f32, f32) = (20.0, 24.0);
/// The row of a month's weekdays' initials.
const INITIALS: f32 = space::MD;
/// Above a month's weeks: its name's line and its initials, with the room under each.
const MONTH_HEADING: f32 = MONTH_NAME.1 + INITIALS + 2.0 * space::SM;
/// The weeks each month is drawn with ([`six_weeks`]), whatever its own, so the months of a row
/// line up.
const WEEKS: f32 = 6.0;
/// The year as large as a page usually is, before it is first laid out.
const USUAL_PAGE: [f32; 2] = [1000.0, 700.0];
/// The room a day's number wants for each point of its size: its two digits and the gap to the
/// next day across, its line down.
const NUMBER_ROOM: [f32; 2] = [2.0, 1.5];
/// Between a day's circle and the next, where the days are packed close.
const DAY_GAP: f32 = 2.0;
/// The ring of the day listed beside the year, where it is shaded.
const LISTED_RING: f32 = 1.5;
/// The smallest a day's number gets in a small page, still easy to read.
const SMALLEST_NUMBER: f32 = 10.0;
/// The least a week is tall: a line of the smallest number. A page too short for the year at
/// that scrolls, rather than crowd its weeks.
const SMALLEST_WEEK: f32 = SMALLEST_NUMBER * NUMBER_ROOM[1];
/// How far apart, across or down, two presses may land and still be a double press, in points.
const DOUBLE_PRESS_SLOP: f32 = 4.0;

/// The last press on a day: where in the window, and when. The day's list opening beside the year
/// moves its months, so the second press of a double rarely lands on the day again: it is told by
/// the press before it, not by what is under it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct DayPress {
    day: Date,
    at: PointerPress,
    when: Instant,
}

impl DayPress {
    /// Whether a press at `next`, now, makes a double press with this one, `interval` seconds
    /// apart at most.
    fn doubled_by(&self, next: PointerPress, interval: f64) -> bool {
        let near = |a: f32, b: f32| (a - b).abs() <= DOUBLE_PRESS_SLOP;
        self.when.elapsed().as_secs_f64() <= interval && near(self.at.x, next.x) && near(self.at.y, next.y)
    }
}

/// The scroll viewport's key, which the months are scrolled by.
const YEAR: &str = "year";

/// The key of the month `day` is in.
fn month_key(day: Date) -> String {
    format!("year-month-{}", day.strftime("%Y-%m"))
}

/// Brings the month `day` is in into sight, on a page too short to show the whole year.
pub(crate) fn show_month(day: Date, tx: &mut Tx) {
    tx.scroll_center_unless_visible_in(YEAR, month_key(day));
}

/// The year page.
pub(crate) fn view<H: CalendarHost>(host: &H, scheme: &Scheme) -> El {
    let half = host.calendar_half();
    let layout = YearLayout::new(half.seen.year_size.get().unwrap_or(USUAL_PAGE));
    let year = half.browsing().anchor().year();
    let seen = half.seen.clone();
    let anchor = half.browsing().anchor();
    // What the person looks at, for a year too tall for the page to keep in sight.
    let looked_at = match half.browsing().aside() {
        Aside::Day(day) => *day,
        Aside::Nothing => anchor,
    };
    let choices = host.calendar_choices();
    let busy = match choices.busy_year {
        true => half.busy.year(host.calendars(), anchor, &half.zone, choices.declined),
        false => Rc::default(),
    };
    // The months fill the page while they fit, and scroll once the page is too short for them.
    let mut months = col()
        .key(YEAR)
        .w_full()
        .h_full()
        .scroll(ScrollSpec::default())
        .on_mount(move |_: &mut H, tx: &mut Tx| {
            tx.scroll_center_unless_visible_in_instant(YEAR, month_key(looked_at));
            tx.live_only();
        })
        // Another size sets the months out otherwise, moving the one looked at.
        .on_layout_any(move |[_, _, width, height], tx: &mut Tx| {
            if keep(&seen.year_size, [width, height], tx) {
                tx.scroll_center_unless_visible_in_instant(YEAR, month_key(looked_at));
            }
        })
        .on_any_press(open_doubled::<H>);
    for first in (1..=12).step_by(layout.columns) {
        let mut months_row = row().key(format!("year-row-{first}")).w_full().grow(1.0);
        for month in first..first + layout.columns as i8 {
            let Ok(month) = Date::new(year, month, 1) else { continue };
            months_row = months_row.child(month_view(host, month, &busy, layout, scheme));
        }
        months = months.child(months_row);
    }
    months
}

/// How the twelve months fit the page: as many across as make their days' numbers largest.
#[derive(Clone, Copy, Debug, PartialEq)]
struct YearLayout {
    /// Months to a row.
    columns: usize,
    /// How wide and how tall a day is.
    cell: [f32; 2],
}

impl YearLayout {
    /// The layout of a page `[width, height]` points large.
    fn new([width, height]: [f32; 2]) -> Self {
        let layout = |columns: usize| {
            let across = width / columns as f32 - 2.0 * MONTH_ROOM[0];
            let down = height / (12 / columns) as f32 - 2.0 * MONTH_ROOM[1] - MONTH_HEADING;
            Self { columns, cell: [(across / 7.0).max(0.0), (down / WEEKS).max(SMALLEST_WEEK)] }
        };
        // The first of those as large as any, so a tie keeps the usual four across.
        COLUMN_CHOICES.into_iter().map(layout).fold(layout(COLUMN_CHOICES[0]), |best, layout| {
            if layout.fitting() > best.fitting() { layout } else { best }
        })
    }

    /// The size of the largest number a day has room for. A short page scrolls rather than squeeze
    /// its weeks, so only a narrow one takes this below the smallest number.
    fn fitting(self) -> f32 {
        (self.cell[0] / NUMBER_ROOM[0]).min(self.cell[1] / NUMBER_ROOM[1])
    }

    /// The side of a day's circle: as large as the other views circle today, smaller where the
    /// days are packed closer.
    fn circle(self) -> f32 {
        (self.cell[0].min(self.cell[1]) - DAY_GAP).clamp(0.0, DAY_NUMBER)
    }

    /// How far a day's circle stands in from the edge of its column: where a month's name starts,
    /// so the name lines up with the days under it.
    fn inset(self) -> f32 {
        (self.cell[0] - self.circle()) / 2.0
    }

    /// `style` set for a day's number: as it is while a day has room for it, smaller with the day
    /// in a small page, never past what still reads.
    fn number(self, style: TextStyle) -> TextStyle {
        TextStyle { size: self.fitting().min(style.size).max(SMALLEST_NUMBER).round(), line_height: 0.0, ..style }
    }
}

/// One month: its name over six weeks, under the initials of their weekdays, each of its days
/// shaded by the events `busy` counts on it. This month's name is in the signal colour, the
/// calendar's "now".
fn month_view<H: CalendarHost>(host: &H, month: Date, busy: &Counts, layout: YearLayout, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let browsing = host.calendar_half().browsing();
    let today = browsing.today();
    let this_month = (month.year(), month.month()) == (today.year(), today.month());
    let key = month_key(month);
    let name_font = TextStyle { size: MONTH_NAME.0, line_height: MONTH_NAME.1, ..k.ty.ui };
    let ink = if this_month { scheme.signal } else { k.c.text_base };
    // As wide as the name, so its hover hugs it; cut short rather than run into the next month.
    let name = row()
        .key(format!("{key}-name"))
        .shrink()
        .px(space::XS)
        .radius(k.radius.sm)
        .role("button")
        .help(format!("Show {}", month_and_year(month)))
        .child(text(ore_calendar::describe::month_name(month.month())).font(name_font).color(ink).truncate());
    let name = k.interactive(name).on_press(move |host: &mut H| {
        show(host, Kind::Month);
        host.calendar_half_mut().browsing_mut().go_to(month);
    });
    let heading = row().w_full().pl((layout.inset() - space::XS).max(0.0)).child(name);
    let weeks = six_weeks(month, browsing.weeks().first);
    let initials = weeks[0].iter().map(|day| {
        row()
            .grow(1.0)
            .min_w(0.0)
            .center()
            .child(text(when::narrow_weekday(*day)).font(k.ty.small).color(k.c.text_muted))
    });
    let listed = match browsing.aside() {
        Aside::Day(day) => Some(*day),
        Aside::Nothing => None,
    };
    let mut days = col().w_full().grow(1.0);
    for week in &weeks {
        let week_days = week.iter().map(|&day| {
            let stands = if day.month() != month.month() {
                Stands::Outside
            } else if day == today {
                Stands::Today
            } else if Some(day) == listed {
                Stands::Listed
            } else {
                Stands::Plain
            };
            day_view::<H>(day, stands, busy.get(&day).copied().unwrap_or(0), layout, scheme)
        });
        days = days.child(row().w_full().grow(1.0).min_h(SMALLEST_WEEK).children(week_days));
    }
    col()
        .key(key)
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .px(MONTH_ROOM[0])
        .py(MONTH_ROOM[1])
        .gap(space::SM)
        .child(heading)
        .child(row().w_full().h(INITIALS).a11y_hidden().children(initials))
        .child(days)
}

/// How a day of a month's six weeks stands out: by being today before being listed beside the
/// year, and not at all as a day of a month either side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stands {
    /// A day of the month before or after, faint: it only fills out the weeks.
    Outside,
    /// One of the month's own days, shaded by how busy it is.
    Plain,
    /// The day listed beside the year: on the ground the kit marks a chosen row with, or, shaded by
    /// how busy it is, ringed, as that ground would look a quieter day's.
    Listed,
    /// Today, in a circle of the signal colour.
    Today,
}

/// A day of a month's weeks: a button with its number when it is one of the month's own days, on a
/// shade as strong as its `events` make it, a faint number alone when it belongs to the month
/// before or after.
fn day_view<H: CalendarHost>(day: Date, stands: Stands, events: u32, layout: YearLayout, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let number = text(day.day().to_string());
    let cell = el().grow(1.0).min_w(0.0).h_full().center();
    if stands == Stands::Outside {
        return cell.a11y_hidden().child(number.font(layout.number(k.ty.ui)).color(k.c.text_faint));
    }
    let shade = match stands {
        Stands::Today => None,
        _ => Heat::of(events).map(|heat| k.c.bg_accent.alpha(heat.alpha())),
    };
    let (font, ink) = match stands {
        Stands::Today => (k.ty.ui_medium, k.c.white),
        // Quieter by its weight alone on a shade, which a grey would sink into.
        _ if is_weekend(day) => (k.ty.ui, if shade.is_some() { k.c.text_base } else { k.c.text_muted }),
        _ => (k.ty.ui_medium, k.c.text_base),
    };
    let side = layout.circle();
    let circle = el().size(side, side).radius(side / 2.0).center().child(number.font(layout.number(font)).color(ink));
    let circle = match (stands, shade) {
        (Stands::Today, _) => circle.fill(scheme.signal),
        (Stands::Listed, None) => circle.fill(k.c.pressed),
        (Stands::Listed, Some(shade)) => circle.fill(shade).border(LISTED_RING, k.c.text_base),
        (_, None) => circle.group_fill(k.c.hover),
        (_, Some(shade)) => circle.fill(shade).group_fill(over(k.c.hover, shade)),
    };
    let cell = match events {
        0 => cell,
        1 => cell.a11y_value("1 event"),
        events => cell.a11y_value(format!("{events} events")),
    };
    cell.key(format!("year-{day}"))
        .hover_group()
        .role("button")
        .label(when::spoken_day(day, stands == Stands::Today))
        .child(circle)
        .on_press(move |host: &mut H, tx: &mut Tx| {
            let half = host.calendar_half_mut();
            half.browsing_mut().list_day(day);
            half.day_press =
                tx.press_point().map(|point| DayPress { day, at: point.window(), when: rune::time::now() });
        })
}

/// Shows the day pressed last once `button`, going down anywhere in the window, makes that a double
/// press; what is under it is not pressed.
fn open_doubled<H: CalendarHost>(host: &mut H, button: PointerButton, at: PointerEvent, tx: &mut Tx) {
    let first = host.calendar_half_mut().day_press.take();
    let doubled = |first: &DayPress| first.doubled_by(at.window(), tx.double_click_interval());
    match first.filter(|first| button == PointerButton::Primary && doubled(first)) {
        Some(DayPress { day, .. }) => {
            tx.cancel_pointer();
            show(host, Kind::Day);
            host.calendar_half_mut().browsing_mut().go_to(day);
        }
        None => tx.live_only(),
    }
}

#[cfg(test)]
mod tests;
