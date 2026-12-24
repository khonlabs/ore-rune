//! The schedule: the page's days that have events, one after another, each under a heading on a
//! tile of its own that stays at the top while its events scroll under it. Days without events are
//! left out, an event over several days is listed under each of them, and a page with none says so.

use jiff::civil::Date;
use ore_calendar::describe::long_date;
use ore_calendar::event::EventId;
use ore_calendar::occurrence::Occurrence;
use ore_ui::widgets::empty_state;
use ore_ui::{Scheme, space, surface};
use rune::{El, Tx, row, text};
use rune_kit::Kit;

use crate::day::{DAY_NUMBER, day_number};
use crate::details::Hang;
use crate::drawn::Drawn;
use crate::header::show_on;
use crate::pen::Pen;
use crate::shown::Place;
use crate::{CalendarHost, Kind, Page, listing, when};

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
    let page = host.calendar_half().browsing().page();
    let mut lines = Vec::new();
    for (place, &day) in page.days().iter().enumerate() {
        let events = drawn.of_day(place);
        if events.len() > 0 {
            lines.push(Line::Heading(day));
            lines.extend(events.map(|occurrence| Line::Event(occurrence.clone(), day)));
        }
    }
    if lines.is_empty() {
        let detail = format!("No events until {}.", long_date(page.last()));
        return empty_state(&scheme.kit, "Nothing Scheduled", &detail).key("schedule-empty");
    }
    listing::page::<H>(list_key(page), lines, scheme)
}

/// A line of the schedule: a day's heading, or an event of the day.
enum Line {
    Heading(Date),
    Event(Occurrence, Date),
}

impl listing::Line for Line {
    fn key(&self) -> String {
        match self {
            Self::Heading(day) => format!("schedule-day-{day}"),
            Self::Event(occurrence, day) => event_key(&occurrence.id(), *day),
        }
    }

    fn is_heading(&self) -> bool {
        matches!(self, Self::Heading(_))
    }

    fn height(&self, k: &Kit) -> Option<f32> {
        Some(match self {
            Self::Heading(_) => DAY_NUMBER.max(k.ty.ui_medium.line_height) + 2.0 * space::XS,
            Self::Event(occurrence, _) => listing::event_height(occurrence, k),
        })
    }

    fn draw<H: CalendarHost>(&self, host: &H, scheme: &Scheme) -> El {
        match self {
            &Self::Heading(day) => {
                let today = day == host.calendar_half().browsing().today();
                let heading = heading(day, today, scheme).on_press(move |host: &mut H| show_on(host, Kind::Day, day));
                surface::tile(&scheme.kit, row().w_full().px(space::SM).py(space::XS)).child(heading)
            }
            Self::Event(occurrence, day) => {
                let id = occurrence.id();
                listing::on_page(&Pen::new(host, scheme), occurrence, *day)
                    .on_press(move |host: &mut H| host.calendar_half_mut().browsing_mut().open(id.clone()))
            }
        }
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
