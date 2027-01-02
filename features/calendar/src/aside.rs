//! The events of a day the month or the year shows, listed in full beside it: a crowded day's,
//! which the month folds away, or any day's, which the year draws none of. Its heading shows the
//! day on its own, and a press on an event shows it there, picked. Escape closes it.

use ore_calendar::event::EventId;
use ore_calendar::layout::days_of;
use ore_ui::{Scheme, icons, space, widgets};
use rune::{El, ScrollSpec, Tx, col, row, text};

use crate::details::Hang;
use crate::drawn::Drawn;
use crate::header::{reveal, show_on};
use crate::pen::Pen;
use crate::place::Place;
use crate::{Aside, CalendarHalf, CalendarHost, Kind, listing, when};

/// How wide the list is.
const WIDTH: f32 = 40.0 * space::GRID;

/// The list beside the page; None while nothing lies beside it.
pub(crate) fn view<H: CalendarHost>(host: &H, scheme: &Scheme) -> Option<El> {
    let k = &scheme.kit;
    let half = host.calendar_half();
    let browsing = half.browsing();
    let Aside::Day(day) = *browsing.aside() else { return None };
    let heading = row()
        .key("aside-day")
        .min_w(0.0)
        .shrink()
        .px(space::XS)
        .radius(k.radius.sm)
        .role("button")
        .help("Show the Day")
        .child(text(when::weekday_and_date(day)).font(k.ty.ui_medium).color(k.c.text_base).truncate());
    let heading = k.interactive(heading).on_press(move |host: &mut H| show_on(host, Kind::Day, day));
    let close = widgets::quiet_button(&icons::CLOSE, "Close")
        .on_press(|host: &mut H| host.calendar_half_mut().browsing_mut().close_aside())
        .build(k)
        .key("aside-close");
    let top = row().w_full().gap(space::XS).center_y().justify_between().px(space::SM).child(heading).child(close);
    let mut list = col().key("aside-events").w_full().grow(1.0).min_h(0.0).px(space::XS).scroll(ScrollSpec::default());
    let listed = half.listed(host.calendars(), day, host.calendar_choices().declined);
    let mut events = listed.of_day(0).peekable();
    if events.peek().is_none() {
        list = list.child(text("No events").font(k.ty.ui).color(k.c.text_muted).padding(space::SM));
    }
    let pen = Pen::new(host, scheme);
    for occurrence in events {
        let id = occurrence.id();
        let listed = listing::event(&pen, occurrence, day).key(event_key(&id));
        list = list.child(listed.on_press(move |host: &mut H| reveal(host, id.clone(), day)));
    }
    Some(
        col()
            .key("aside")
            .w(WIDTH)
            .h_full()
            .py(space::SM)
            .gap(space::SM)
            .border_sides([0.0, 0.0, 0.0, 0.5], k.c.border_muted)
            // Wherever the keyboard is, as a popover's does.
            .on_escape(|host: &mut H, _: &mut Tx| host.calendar_half_mut().browsing_mut().close_aside())
            .child(top)
            .child(list),
    )
}

/// The key of event `id` in the list.
fn event_key(id: &EventId) -> String {
    format!("aside-{}", when::event_key(id))
}

/// Where the list beside the page shows event `id` of `drawn`, the page's: None where it doesn't, or
/// the editor lies there in its place.
pub(crate) fn place(half: &CalendarHalf, drawn: &Drawn, id: &EventId) -> Option<Place> {
    let Aside::Day(day) = half.browsing().aside() else { return None };
    let (first, last) = days_of(&drawn.find(id)?.time, half.zone());
    let listed = !half.editor.is_beside() && (first..=last).contains(day);
    listed.then(|| Place::new(event_key(id), Hang::Beside))
}

#[cfg(test)]
mod tests;
