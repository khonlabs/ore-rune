//! The schedule: the page's days that have events, and today whether it has any or not, one after
//! another under their months. Each day's number and weekday stand beside its events, and stay in
//! sight while they scroll by, as its month's name does above them. Days without events are left
//! out, an event over several days is listed under each of them, and a page with none says so. A
//! line across today tells the events that have started from those to come. The page's foot goes on
//! to the next.

use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use ore_calendar::describe::long_date;
use ore_calendar::event::EventId;
use ore_calendar::occurrence::Occurrence;
use ore_calendar::time::EventTime;
use ore_ui::widgets::empty_state_with_actions;
use ore_ui::{Scheme, space, surface};
use rune::{El, GrowthSpec, Tx, col, el, memo, row, text};
use rune_kit::{Button, ButtonVariant, Kit};

use crate::day::day_number;
use crate::details::{self, Hang};
use crate::drawn::Drawn;
use crate::header::{move_page, show_on};
use crate::keys::stepping;
use crate::pen::{Pen, presses};
use crate::place::Place;
use crate::{CalendarHost, Kind, Page, listing, month_and_year, when};

/// How wide a day's number and weekday stand beside its events.
const RAIL: f32 = 10.0 * space::GRID;
/// How wide a day grows: its number and weekday, and its events.
const DAY: f32 = RAIL + listing::MEASURE;
/// The line of now among today's events: how tall it stands between two, how thick it is, and the
/// dot where it starts.
const NOW: f32 = space::SM;
const NOW_LINE: f32 = 2.0;
/// The room under the page's last day, round the button that goes on to the next page.
const FOOT: f32 = 9.0 * space::GRID;

/// The key of the list of `page`'s days: another for each page, which opens at its top.
fn list_key(page: &Page) -> String {
    format!("schedule-from-{}", page.first())
}

/// Goes back to the first day of the schedule's `page`.
pub(crate) fn show_first_day(page: &Page, tx: &mut Tx) {
    tx.scroll_to_y(list_key(page), 0.0);
}

/// The schedule page.
pub(crate) fn view<H: CalendarHost>(host: &H, drawn: &Drawn, scheme: &Scheme) -> El {
    let half = host.calendar_half();
    let (page, today) = (half.browsing().page(), half.browsing().today());
    let is_listed = |&(place, day): &(usize, Date)| day == today || drawn.of_day(place).len() > 0;
    let days = page.days().iter().copied().enumerate();
    if days.clone().all(|(place, _)| drawn.of_day(place).len() == 0) {
        let detail = format!("No events until {}.", long_date(page.last()));
        let on = next_page::<H>(page, &scheme.kit);
        return empty_state_with_actions(&scheme.kit, "Nothing Scheduled", &detail, on).key("schedule-empty");
    }
    let mut lines = Vec::new();
    let mut last_month = None;
    for (place, date) in days.filter(is_listed) {
        let month = date.first_of_month();
        if last_month.replace(month) != Some(month) {
            lines.push(Line::Month(month));
        }
        let events: Vec<Occurrence> = drawn.of_day(place).cloned().collect();
        let started = (date == today).then(|| started(&events, half.now(), half.zone())).flatten();
        lines.push(Line::Day(Day { date, events, started }));
    }
    lines.push(Line::Foot);
    listing::page::<H>(list_key(page), lines, scheme)
}

/// How many of today's `events` have started by `now`, for the line of now to stand after them: None
/// while they all take the whole day, which no line stands among.
fn started(events: &[Occurrence], now: Timestamp, zone: &TimeZone) -> Option<usize> {
    let any_timed = events.iter().any(|event| matches!(event.time, EventTime::Timed { .. }));
    any_timed.then(|| events.partition_point(|event| event.time.window(zone).start <= now))
}

/// A line of the schedule.
enum Line {
    /// What heads a month's days, by its first.
    Month(Date),
    Day(Day),
    /// The way on to the next page.
    Foot,
}

/// A day the schedule lists, and its events in the order they are listed.
struct Day {
    date: Date,
    events: Vec<Occurrence>,
    /// How many of them have started, on today while the line of now stands among them.
    started: Option<usize>,
}

impl listing::Line for Line {
    fn key(&self) -> String {
        match self {
            Self::Month(first) => format!("schedule-month-{first}"),
            Self::Day(day) => day_key(day.date),
            Self::Foot => "schedule-foot".to_owned(),
        }
    }

    fn is_heading(&self) -> bool {
        matches!(self, Self::Month(_))
    }

    fn height(&self, k: &Kit) -> Option<f32> {
        Some(match self {
            Self::Month(_) => listing::HEADING,
            Self::Day(day) => day.height(k),
            Self::Foot => FOOT,
        })
    }

    fn draw<H: CalendarHost>(&self, host: &H, scheme: &Scheme) -> El {
        let k = &scheme.kit;
        match self {
            &Self::Month(first) => listing::heading(scheme, month_and_year(first)),
            Self::Day(day) => day.draw(host, scheme),
            Self::Foot => {
                let page = host.calendar_half().browsing().page();
                row().w_full().h(FOOT).center_y().pl(RAIL + 2.0 * space::SM).child(next_page::<H>(page, k))
            }
        }
    }
}

impl Day {
    /// How tall it is drawn.
    fn height(&self, k: &Kit) -> f32 {
        let events: f32 = self.events.iter().map(|event| listing::event_height(event, k)).sum();
        let nothing = if self.events.is_empty() { listing::line_height(k) } else { 0.0 };
        let now = if self.started.is_some() { NOW } else { 0.0 };
        events + nothing + now + 2.0 * space::SM
    }

    /// The day, kept drawn until what it is drawn by changes.
    fn draw<H: CalendarHost>(&self, host: &H, scheme: &Scheme) -> El {
        let pen = Pen::new(host, scheme);
        let today = self.date == pen.half.browsing().today();
        let drawn_by = (pen.draws(&self.events), today, self.started);
        memo(day_key(self.date), drawn_by, || self.lay_out(&pen, today))
    }

    /// Its number and weekday beside its events, a line over them all from the day before.
    fn lay_out<H: CalendarHost>(&self, pen: &Pen<H>, today: bool) -> El {
        let (scheme, k) = (pen.scheme, &pen.scheme.kit);
        let mut events: Vec<El> = self.events.iter().map(|event| self.event(pen, event)).collect();
        if let Some(started) = self.started {
            events.insert(started, now_line(scheme));
        }
        if events.is_empty() {
            let nothing = text("No events").font(k.ty.ui).color(k.c.text_muted);
            events.push(row().key("nothing").h(listing::line_height(k)).px(space::SM).center_y().child(nothing));
        }
        row()
            .max_w(DAY)
            .mx(space::SM)
            .py(space::SM)
            .border_sides([surface::LINE, 0.0, 0.0, 0.0], surface::hairline(k))
            .child(col().w(RAIL).child(heading::<H>(self.date, today, scheme)))
            .child(col().key("events").grow(1.0).min_w(0.0).growth(GrowthSpec::default()).children(events))
    }

    /// `occurrence`, one of its events: a press opens its details, a secondary press its menu.
    fn event<H: CalendarHost>(&self, pen: &Pen<H>, occurrence: &Occurrence) -> El {
        let id = occurrence.id();
        let key = event_key(&id, self.date);
        presses::<H>(listing::event(pen, occurrence, self.date), id).key(key).animate_layout()
    }
}

/// The key of `day`'s line.
fn day_key(day: Date) -> String {
    format!("schedule-day-{day}")
}

/// The key of event `id` listed under `day`.
fn event_key(id: &EventId, day: Date) -> String {
    format!("schedule-{}", when::event_key_on(id, day))
}

/// Where the schedule's `page` lists event `id` first, whether its day is built or not: None when
/// `drawn` hasn't the event. Its details lie beside the days where the page has room for them, and
/// cover none of the events after it.
pub(crate) fn place(page: &Page, drawn: &Drawn, id: &EventId) -> Option<Place> {
    let is_on = |place: usize| drawn.of_day(place).any(|occurrence| occurrence.is(id));
    let &day = page.days().iter().enumerate().find(|&(place, _)| is_on(place))?.1;
    let width = rune::memo::layout_with(&list_key(page), |[_, _, width, _]: [f32; 4]| width);
    let has_room = width.is_some_and(|width| width >= DAY + details::WIDTH + 2.0 * space::MD);
    let hang = if has_room { Hang::Beside } else { Hang::Under };
    Some(Place { key: event_key(id, day), hang, line: Some(day_key(day)) })
}

/// `day`'s number, today's in the signal colour, and its weekday, beside its first event, and under
/// its month's name while the rest scroll by. A press shows the day alone.
fn heading<H: CalendarHost>(day: Date, today: bool, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let ink = if today { k.c.text_base } else { k.c.text_muted };
    let heading = row()
        .key(format!("schedule-day-{day}-heading"))
        .gap(space::SM)
        .center_y()
        .px(space::XS)
        .py(space::XS)
        .radius(k.radius.sm)
        .role("button")
        .label(when::spoken_day(day, today))
        .help("Show the Day")
        .child(day_number(day, today, scheme))
        .child(text(when::short_weekday(day)).font(k.ty.ui).color(ink));
    let heading = k.interactive(heading).on_press(move |host: &mut H| show_on(host, Kind::Day, day));
    listing::beside_title(heading, k).sticky_top(listing::HEADING + space::SM)
}

/// The line of now between today's events that have started and those to come, in the signal
/// colour: the calendar's "now".
fn now_line(scheme: &Scheme) -> El {
    let dot = el().size(NOW, NOW).radius(NOW / 2.0).fill(scheme.signal);
    let line = el().grow(1.0).h(NOW_LINE).fill(scheme.signal);
    row().key("now").w_full().h(NOW).px(space::SM).center_y().a11y_hidden().child(dot).child(line)
}

/// The button that goes on to the page after `page`.
fn next_page<H: CalendarHost>(page: &Page, k: &Kit) -> El {
    Button::new(stepping(page, 1))
        .variant(ButtonVariant::Neutral)
        .on_press(|host: &mut H| move_page(host, |browsing| browsing.step(1)))
        .build(k)
        .key("schedule-next")
}

#[cfg(test)]
mod tests;
