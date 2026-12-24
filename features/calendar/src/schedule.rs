//! The schedule: the page's days that have events, one after another, each under a heading on a
//! tile of its own that stays at the top while its events scroll under it. Days without events are
//! left out, an event over several days is listed under each of them, and a page with none says so.

use std::borrow::Cow;
use std::rc::Rc;

use jiff::civil::Date;
use ore_calendar::describe::long_date;
use ore_calendar::event::EventId;
use ore_ui::widgets::empty_state;
use ore_ui::{Scheme, space, surface};
use rune::{El, GrowthSpec, ScrollSpec, Tx, col, el, row, text};

use crate::day::day_number;
use crate::details::Hang;
use crate::drawn::Drawn;
use crate::header::show_on;
use crate::pen::Pen;
use crate::shown::Place;
use crate::{CalendarHost, Kind, Page, listing, when};

/// How wide an event's row grows: room for its time, title, place and answer together, which a
/// wide window would otherwise pull apart.
pub(crate) const MEASURE: f32 = 90.0 * space::GRID;

/// About how tall a line is, until it is built: an event without a place, or a heading.
const USUAL_LINE: f32 = 4.5 * space::GRID;

/// The key of the list of `page`'s days: another for each page, which opens at its top.
fn list_key(page: &Page) -> String {
    format!("schedule-from-{}", page.first())
}

/// Goes back to the first day of the schedule's `page`.
pub(crate) fn show_first_day(page: &Page, tx: &mut Tx) {
    tx.scroll_to_y(list_key(page), 0.0);
}

/// A line of the schedule: a day's heading, or the `nth` of its events; the day by its place on the
/// page.
#[derive(Clone, Copy)]
enum Line {
    Heading { place: usize },
    Event { place: usize, nth: usize },
}

/// The schedule page. Its lines are built as they come near what shows of it.
pub(crate) fn view<H: CalendarHost>(host: &H, drawn: &Rc<Drawn>, scheme: &Scheme) -> El {
    let page = host.calendar_half().browsing().page();
    let mut headings = Vec::new();
    let mut lines = Vec::new();
    for place in 0..page.days().len() {
        let events = drawn.of_day(place).len();
        if events > 0 {
            headings.push(lines.len());
            lines.push(Line::Heading { place });
            lines.extend((0..events).map(|nth| Line::Event { place, nth }));
        }
    }
    if lines.is_empty() {
        let detail = format!("No events until {}.", long_date(page.last()));
        return empty_state(&scheme.kit, "Nothing Scheduled", &detail).key("schedule-empty");
    }
    let count = lines.len();
    let listed = Rc::new(Listed { days: page.days().to_vec(), drawn: Rc::clone(drawn), lines });
    let (keys, scheme) = (Rc::clone(&listed), scheme.clone());
    let rows = col()
        .key("schedule-lines")
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            USUAL_LINE,
            move |_: &H, line| Cow::Owned(keys.key(line)),
            move |host: &H, line| listed.line(host, line, &scheme),
        )
        .virtual_sticky_headers(headings);
    // Inset, so the headings' tiles stay off the page's edge.
    col().key(list_key(page)).w_full().h_full().px(space::XS).pb(space::LG).scroll(ScrollSpec::default()).child(rows)
}

/// The lines of a page.
struct Listed {
    days: Vec<Date>,
    drawn: Rc<Drawn>,
    lines: Vec<Line>,
}

impl Listed {
    fn key(&self, line: usize) -> String {
        match self.lines[line] {
            Line::Heading { place } => format!("schedule-day-{}", self.days[place]),
            Line::Event { place, nth } => match self.drawn.of_day(place).nth(nth) {
                Some(occurrence) => event_key(&occurrence.id(), self.days[place]),
                None => String::new(),
            },
        }
    }

    fn line<H: CalendarHost>(&self, host: &H, line: usize, scheme: &Scheme) -> El {
        // Its words keep to the line's width as the page makes room for what opens beside it.
        let line = match self.lines[line] {
            Line::Heading { place } => {
                let day = self.days[place];
                let today = day == host.calendar_half().browsing().today();
                let heading = heading(day, today, scheme).on_press(move |host: &mut H| show_on(host, Kind::Day, day));
                surface::tile(&scheme.kit, row().w_full().px(space::SM).py(space::XS)).child(heading)
            }
            Line::Event { place, nth } => {
                let Some(occurrence) = self.drawn.of_day(place).nth(nth) else { return el() };
                let id = occurrence.id();
                listing::event(&Pen::new(host, scheme), occurrence, self.days[place])
                    .max_w(MEASURE)
                    .mx(space::SM)
                    .on_press(move |host: &mut H| host.calendar_half_mut().browsing_mut().open(id.clone()))
            }
        };
        line.animate_layout()
    }
}

/// The key of event `id` listed under `day`.
fn event_key(id: &EventId, day: Date) -> String {
    format!("schedule-{}", when::event_key_on(id, day))
}

/// Where the schedule's `page` lists event `id` first, whether that line is built or not: None when
/// `drawn` hasn't the event.
pub(crate) fn place(page: &Page, drawn: &Drawn, id: &EventId) -> Option<Place> {
    let is_on = |place: usize| drawn.of_day(place).any(|occurrence| occurrence.is(id));
    let day = page.days().iter().enumerate().find(|&(place, _)| is_on(place))?.1;
    Some(Place { key: event_key(id, *day), hang: Hang::Under })
}

/// What heads `day`: its number, today's in the signal colour, its weekday and date, and "Today"
/// on today. A press shows the day alone.
fn heading(day: Date, today: bool, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let mut heading = row()
        .key(format!("schedule-day-{day}-heading"))
        .min_w(0.0)
        .shrink()
        .gap(space::SM)
        .center_y()
        .px(space::XS)
        .radius(k.radius.sm)
        .role("button")
        .help("Show the Day")
        .child(day_number(day, today, scheme))
        .child(text(when::weekday_and_date(day)).font(k.ty.ui_medium).color(k.c.text_base).truncate());
    if today {
        heading = heading.child(text("Today").font(k.ty.small).color(k.c.text_muted));
    }
    k.interactive(heading)
}

#[cfg(test)]
mod tests;
