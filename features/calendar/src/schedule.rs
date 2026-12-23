//! The schedule: the page's days that have events, one after another, each under a heading on a
//! tile of its own that stays at the top while its events scroll under it. Days without events are
//! left out, an event over several days is listed under each of them, and a page with none says so.

use jiff::civil::Date;
use ore_calendar::describe::long_date;
use ore_calendar::occurrence::Occurrence;
use ore_ui::widgets::empty_state;
use ore_ui::{Scheme, space, surface};
use rune::{El, ScrollSpec, Tx, col, row, text};

use crate::day::day_number;
use crate::details::Hang;
use crate::drawn::Drawn;
use crate::header::show;
use crate::look::{Look, faded_before};
use crate::{CalendarHost, Kind, Page, listing, when};

/// How wide an event's row grows: room for its time, title, place and answer together, which a
/// wide window would otherwise pull apart.
pub(crate) const MEASURE: f32 = 90.0 * space::GRID;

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
    let page = half.browsing().page();
    let zone = half.zone();
    let days: Vec<(Date, Vec<&Occurrence>)> = page
        .days()
        .iter()
        .enumerate()
        .map(|(place, &day)| (day, drawn.of_day(place, day, zone)))
        .filter(|(_, events)| !events.is_empty())
        .collect();
    if days.is_empty() {
        let detail = format!("No events until {}.", long_date(page.last()));
        return empty_state(&scheme.kit, "Nothing Scheduled", &detail).key("schedule-empty");
    }
    // Inset, so the headings' tiles stay off the page's edge.
    let mut list =
        col().key(list_key(page)).w_full().h_full().px(space::XS).pb(space::LG).scroll(ScrollSpec::default());
    for (day, events) in days {
        list = list.child(day_events(host, day, &events, scheme));
    }
    list
}

/// `day`'s heading over its `events`: the heading stays at the top while they scroll under it,
/// until the next day's pushes it away.
fn day_events<H: CalendarHost>(host: &H, day: Date, events: &[&Occurrence], scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let half = host.calendar_half();
    let browsing = half.browsing();
    let zone = half.zone();
    let key = format!("schedule-day-{day}");
    let heading = surface::tile(k, row().w_full().px(space::SM).py(space::XS)).sticky_top(0.0).child(
        heading(day, day == browsing.today(), &key, scheme).on_press(move |host: &mut H| {
            show(host, Kind::Day);
            host.calendar_half_mut().browsing_mut().go_to(day);
        }),
    );
    let mut section = col().key(key).w_full().child(heading);
    for occurrence in events {
        let id = occurrence.id();
        let look =
            Look::new(occurrence, host.calendars(), zone, faded_before(host), browsing.picked() == Some(&id), scheme);
        let key = format!("schedule-{}", when::event_key_on(&id, day));
        half.drew(&id, &key, Hang::Under);
        let listed = listing::event(occurrence, &look, day, zone, scheme)
            .key(key)
            .on_press(move |host: &mut H| host.calendar_half_mut().browsing_mut().open(id.clone()));
        section = section.child(row().w_full().px(space::SM).child(listed.max_w(MEASURE)));
    }
    section
}

/// What heads `day`: its number, today's in the signal colour, its weekday and date, and "Today"
/// on today. A press shows the day alone.
fn heading(day: Date, today: bool, key: &str, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let mut heading = row()
        .key(format!("{key}-heading"))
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
