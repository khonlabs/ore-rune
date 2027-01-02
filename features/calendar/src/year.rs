//! The year view: twelve months filling the page, the years going on without end as they are
//! scrolled ([`Strip`]), a row of months at a time; January says which year it starts. Each month is as
//! a wall calendar sets it out, six weeks under its name with nothing on the days but their
//! numbers: working days in ink, weekends quieter, the days of the months either side faint, and
//! today in the signal colour. Each day is shaded by how busy it is, as Apple Calendar's year view
//! can be, while the person chose so ([`Heat`]). A press on a day lists its events beside the year, a
//! double press shows the day ([`DayPress`]), and a month's name shows the month.

use std::rc::Rc;

use jiff::civil::{Date, Weekday};
use ore_calendar::grid::{counted_month, is_weekend, month_count, month_start, six_weeks};
use ore_ui::{Scheme, format, space};
use rune::{Align, El, PointerButton, PointerEvent, PointerPress, TextStyle, Tx, col, memo, row, text};

use crate::busyness::{Counts, Heat};
use crate::day::DAY_NUMBER;
use crate::header::{scroll_page, show_on};
use crate::page::month_and_year;
use crate::strip::Strip;
use crate::{Aside, Browsing, CalendarHost, Kind, when};

/// Months across, four first as calendars lay a year out: whole divisors of twelve, so each year
/// fills its rows, down to one under the other on a page too narrow for two.
const COLUMN_CHOICES: [i32; 5] = [4, 6, 3, 2, 1];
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
/// Above, between and below a row's months' weeks.
const AROUND_WEEKS: f32 = MONTH_HEADING + 2.0 * MONTH_ROOM[1];
/// How little of a row, as its height rounds, may be out of sight for it to be whole.
const WHOLE_ENOUGH: f32 = 0.01;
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

/// The last press on a day: where in the window, and when by the window's own clock ([`Tx::clock`]).
/// The day's list opening beside the year moves its months, so the second press of a double rarely
/// lands on the day again: it is told by the press before it, not by what is under it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct DayPress {
    day: Date,
    at: PointerPress,
    when: f64,
}

impl DayPress {
    /// Whether the press `tx` runs for, at `next`, makes a double press with this one.
    fn doubled_by(&self, next: PointerPress, tx: &Tx) -> bool {
        let near = |a: f32, b: f32| (a - b).abs() <= DOUBLE_PRESS_SLOP;
        tx.clock() - self.when <= tx.double_click_interval() && near(self.at.x, next.x) && near(self.at.y, next.y)
    }
}

/// The key of the months' viewport, which they are scrolled by.
const YEAR: &str = "year";
/// How many months a year has.
const MONTHS: i32 = 12;

/// The key of the month `day` is in.
fn month_key(day: Date) -> String {
    format!("year-month-{}", day.strftime("%Y-%m"))
}

/// Glides to where the page is, once it moved by itself.
pub(crate) fn glide<H: CalendarHost>(host: &H, tx: &mut Tx) {
    let half = host.calendar_half();
    let size = half.seen.months.get().map_or(USUAL_PAGE, |[_, _, width, height]| [width, height]);
    strip(half.browsing(), YearLayout::new(size)).glide(&half.seen.top_months, tx);
}

/// The rows of months, laid out as `layout` says, those of the page in sight.
fn strip(browsing: &Browsing, layout: YearLayout) -> Strip {
    let page = browsing.page();
    let top = match page.scrolled() {
        Some(top) => layout.row(top),
        None => layout.opening_row(page.anchor()),
    };
    // Opening beside the year, a day's list sets the months out otherwise: the day stays in sight.
    let opening = match browsing.aside() {
        Aside::Day(day) => top.clamp(layout.row(*day) + 1 - layout.in_sight, layout.row(*day)),
        Aside::Nothing => top,
    };
    let made = format!("year-by-{}", layout.columns);
    Strip { key: YEAR, made, height: layout.row_height(), in_sight: layout.in_sight, top, opening }
}

/// The year page.
pub(crate) fn view<H: CalendarHost>(host: &H, scheme: &Scheme) -> El {
    let half = host.calendar_half();
    let browsing = half.browsing();
    let layout = YearLayout::new(rune::memo::layout_size(YEAR).unwrap_or(USUAL_PAGE));
    half.busy.keep_years_near(browsing.anchor());
    let scheme = scheme.clone();
    let months = strip(browsing, layout).view(
        Rc::clone(&half.seen.top_months),
        move |row| format!("year-row-{}", layout.month(row).strftime("%Y-%m")),
        move |host: &H, row| months_row(host, layout.month(row), layout, &scheme),
        move |host: &mut H, top| scroll_page(host, layout.month(top), layout.month(top + layout.in_sight / 2)),
    );
    let seen = Rc::clone(&half.seen);
    months.on_layout_any(move |rect, _: &mut Tx| seen.months.set(Some(rect))).on_any_press(open_doubled::<H>)
}

/// The row of months from `first`, the first of its own.
fn months_row<H: CalendarHost>(host: &H, first: Date, layout: YearLayout, scheme: &Scheme) -> El {
    let half = host.calendar_half();
    let choices = host.calendar_choices();
    let busy = match choices.busy_year {
        true => half.busy.year(host.calendars(), first, &half.zone, choices.declined),
        false => Rc::default(),
    };
    let months = (0..layout.columns).map(|month| month_view(host, month_start(first, month), &busy, layout, scheme));
    row().w_full().children(months)
}

/// How the twelve months fit the page: as many across as make their days' numbers largest.
#[derive(Clone, Copy, Debug, PartialEq)]
struct YearLayout {
    /// Months to a row.
    columns: i32,
    /// How wide and how tall a day is.
    cell: [f32; 2],
    /// How many rows are whole in sight: the year's, unless the page is too short for it.
    in_sight: i32,
}

impl YearLayout {
    /// The layout of a page `[width, height]` points large.
    fn new([width, height]: [f32; 2]) -> Self {
        let layout = |columns: i32| {
            let across = width / columns as f32 - 2.0 * MONTH_ROOM[0];
            // In whole points, so none is blurred as they scroll.
            let down = (height / (MONTHS / columns) as f32).floor() - AROUND_WEEKS;
            let cell = [(across / 7.0).max(0.0), (down / WEEKS).max(SMALLEST_WEEK)];
            let layout = Self { columns, cell, in_sight: MONTHS / columns };
            let whole = (height / layout.row_height() + WHOLE_ENOUGH).floor() as i32;
            Self { in_sight: whole.clamp(1, layout.in_sight), ..layout }
        };
        // The first of those as large as any, so a tie keeps the usual four across.
        COLUMN_CHOICES.into_iter().map(layout).fold(layout(COLUMN_CHOICES[0]), |best, layout| {
            if layout.fitting() > best.fitting() { layout } else { best }
        })
    }

    /// How tall a row of months is.
    fn row_height(self) -> f32 {
        self.cell[1] * WEEKS + AROUND_WEEKS
    }

    /// The row the month `day` is in is in, counted from the one January 2000 starts.
    fn row(self, day: Date) -> i32 {
        month_count(day).div_euclid(self.columns)
    }

    /// The first month of `row`.
    fn month(self, row: i32) -> Date {
        counted_month(row * self.columns)
    }

    /// The row at the top of the page as it opens on `day`: the year's first, or, on a page too short
    /// for the whole year, one that has `day`'s month in the middle of those of its year.
    fn opening_row(self, day: Date) -> i32 {
        let first = self.row(day.first_of_year());
        let hidden = MONTHS / self.columns - self.in_sight;
        first + (self.row(day) - first - (self.in_sight - 1) / 2).clamp(0, hidden)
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

    /// The room either side of a day's circle, across and down. A month's name starts as far in as
    /// its first circle, so the name lines up with the days under it.
    fn around_circle(self) -> [f32; 2] {
        self.cell.map(|side| (side - self.circle()).max(0.0) / 2.0)
    }

    /// `style` set for a day's number: as it is while a day has room for it, smaller with the day
    /// in a small page, never past what still reads.
    fn number(self, style: TextStyle) -> TextStyle {
        TextStyle { size: self.fitting().min(style.size).max(SMALLEST_NUMBER).round(), line_height: 0.0, ..style }
    }
}

/// What a month draws its days by, besides their numbers.
#[derive(Hash)]
struct Days {
    today: Date,
    /// The one listed beside the year.
    listed: Option<Date>,
    /// The events on each that has any.
    busy: Counts,
    /// The day their weeks start on.
    first: Weekday,
}

/// One month, drawn anew only once something it is drawn from changed: a row of months coming into
/// sight leaves the others, hundreds of days, as they are.
fn month_view<H: CalendarHost>(host: &H, month: Date, busy: &Counts, layout: YearLayout, scheme: &Scheme) -> El {
    let browsing = host.calendar_half().browsing();
    let own = month..=month.last_of_month();
    let listed = match browsing.aside() {
        Aside::Day(day) if own.contains(day) => Some(*day),
        _ => None,
    };
    let busy = busy.range(own).map(|(&day, &events)| (day, events)).collect();
    let days = Days { today: browsing.today(), listed, busy, first: browsing.weeks().first };
    let sized = (layout.columns, layout.cell.map(f32::to_bits));
    memo(month_key(month), (&days, sized, scheme), || draw_month::<H>(month, &days, layout, scheme))
}

/// One month: its name over six weeks, under the initials of their weekdays, each of its days shaded
/// by its events. This month's name is in the signal colour, the calendar's "now".
fn draw_month<H: CalendarHost>(month: Date, days: &Days, layout: YearLayout, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let Days { today, listed, ref busy, first } = *days;
    let this_month = (month.year(), month.month()) == (today.year(), today.month());
    let key = month_key(month);
    let name_font = TextStyle { size: MONTH_NAME.0, line_height: MONTH_NAME.1, ..k.ty.ui };
    let ink = if this_month { scheme.signal } else { k.c.text_base };
    // As wide as the name, so its hover hugs it; cut short rather than run into the next month.
    let mut name = row()
        .key(format!("{key}-name"))
        .shrink()
        .px(space::XS)
        .gap(space::XS)
        .radius(k.radius.sm)
        .role("button")
        .help(format!("Show {}", month_and_year(month)))
        .child(text(ore_calendar::describe::month_name(month.month())).font(name_font).color(ink).truncate());
    if month.month() == 1 {
        // Where one year ends and the next starts, as they are scrolled.
        name = name.child(text(month.year().to_string()).font(name_font).color(k.c.text_muted));
    }
    let name = k.interactive(name).on_press(move |host: &mut H| show_on(host, Kind::Month, month));
    let heading = row().w_full().pl((layout.around_circle()[0] - space::XS).max(0.0)).child(name);
    let weeks = six_weeks(month, first);
    let initials = weeks[0].iter().map(|day| {
        let initial = text(when::narrow_weekday(*day)).font(k.ty.small).color(k.c.text_muted);
        initial.align(Align::Center).grow(1.0).min_w(0.0)
    });
    let mut rows = col().w_full().grow(1.0);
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
        rows = rows.child(row().w_full().grow(1.0).min_h(SMALLEST_WEEK).center_y().children(week_days));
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
        .child(rows)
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
/// before or after. One element, as a year in sight is hundreds of them: the circle its number is in
/// the middle of, pressed from anywhere in the room it has.
fn day_view<H: CalendarHost>(day: Date, stands: Stands, events: u32, layout: YearLayout, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let (side, [across, down]) = (layout.circle(), layout.around_circle());
    let number = text(day.day().to_string()).align(Align::Center).align_y(Align::Center).size(side, side).mx(across);
    if stands == Stands::Outside {
        return number.font(layout.number(k.ty.ui)).color(k.c.text_faint).a11y_hidden();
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
    let circle = number.font(layout.number(font)).color(ink).radius(side / 2.0);
    let mut circle = match (stands, shade) {
        (Stands::Today, _) => circle.fill(scheme.signal),
        (Stands::Listed, None) => circle.fill(k.c.pressed),
        (Stands::Listed, Some(shade)) => circle.fill(shade).border(LISTED_RING, k.c.text_base),
        (_, None) => circle,
        (_, Some(shade)) => circle.fill(shade),
    };
    if events > 0 {
        circle = circle.a11y_value(format::counted(events as usize, "event", "events"));
    }
    k.interactive(circle)
        .key(format!("year-{day}"))
        .hit_slop_xy(across, down)
        .role("button")
        .label(when::spoken_day(day, stands == Stands::Today))
        .on_press(move |host: &mut H, tx: &mut Tx| {
            let half = host.calendar_half_mut();
            half.browsing_mut().list_day(day);
            half.day_press = tx.press_point().map(|point| DayPress { day, at: point.window(), when: tx.clock() });
        })
}

/// Shows the day pressed last once `button`, going down anywhere in the window, makes that a double
/// press; what is under it is not pressed.
fn open_doubled<H: CalendarHost>(host: &mut H, button: PointerButton, at: PointerEvent, tx: &mut Tx) {
    let first = host.calendar_half_mut().day_press.take();
    match first.filter(|first| button == PointerButton::Primary && first.doubled_by(at.window(), tx)) {
        Some(DayPress { day, .. }) => {
            tx.cancel_pointer();
            show_on(host, Kind::Day, day);
        }
        None => tx.live_only(),
    }
}

#[cfg(test)]
mod tests;
