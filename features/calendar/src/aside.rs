//! The events of a day the month or the year shows, listed in full beside it: a crowded day's,
//! which the month folds away, or any day's, which the year draws none of. Its heading shows the
//! day on its own, and a press on an event shows it there, picked. Escape closes it.

use ore_ui::{Scheme, icons, space};
use rune::{El, ScrollSpec, Tx, col, row, text};
use rune_kit::{IconButton, IconButtonVariant};

use crate::details::Hang;
use crate::drawn::Drawn;
use crate::header::{reveal, show};
use crate::look::{Look, faded_before};
use crate::{Aside, CalendarHost, Kind, listing, when};

/// How wide the list is.
const WIDTH: f32 = 40.0 * space::GRID;

/// The list beside the page; None while nothing lies beside it.
pub(crate) fn view<H: CalendarHost>(host: &H, drawn: &Drawn, scheme: &Scheme) -> Option<El> {
    let k = &scheme.kit;
    let half = host.calendar_half();
    let browsing = half.browsing();
    let Aside::Day(day) = *browsing.aside() else { return None };
    let zone = half.zone();
    let place = browsing.page().days().binary_search(&day).ok()?;
    let heading = row()
        .key("aside-day")
        .min_w(0.0)
        .shrink()
        .px(space::XS)
        .radius(k.radius.sm)
        .role("button")
        .help("Show the Day")
        .child(text(when::weekday_and_date(day)).font(k.ty.ui_medium).color(k.c.text_base).truncate());
    let heading = k.interactive(heading).on_press(move |host: &mut H| {
        show(host, Kind::Day);
        host.calendar_half_mut().browsing_mut().go_to(day);
    });
    let close = IconButton::new(&icons::CLOSE)
        .variant(IconButtonVariant::GhostMuted)
        .label("Close")
        .help("Close")
        .on_press(|host: &mut H| host.calendar_half_mut().browsing_mut().close_aside())
        .build(k)
        .key("aside-close");
    let top = row().w_full().gap(space::XS).center_y().justify_between().px(space::SM).child(heading).child(close);
    let mut list = col().key("aside-events").w_full().grow(1.0).min_h(0.0).px(space::XS).scroll(ScrollSpec::default());
    let events = drawn.of_day(place, day, zone);
    if events.is_empty() {
        list = list.child(text("No events").font(k.ty.ui).color(k.c.text_muted).padding(space::SM));
    }
    for occurrence in events {
        let id = occurrence.id();
        let look =
            Look::new(occurrence, host.calendars(), zone, faded_before(host), browsing.picked() == Some(&id), scheme);
        let key = format!("aside-{}", when::event_key(&id));
        half.drew(&id, &key, Hang::Beside);
        let listed = listing::event(occurrence, &look, day, zone, scheme)
            .key(key)
            .on_press(move |host: &mut H| reveal(host, id.clone(), day));
        list = list.child(listed);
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

#[cfg(test)]
mod tests;
