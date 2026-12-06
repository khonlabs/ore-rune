//! An event's details, hanging from it once the person picks it: when it happens and how it
//! repeats, how to join its call, where it is, who is coming, its notes and files, its calendar and
//! its reminders. Nothing lies under them: the page still answers presses, and one on another event
//! shows that one's instead, one on an empty hour lets go of the event. Escape closes them,
//! wherever the keyboard is, the event staying picked.
//!
//! A link in them opens at once when nothing about it could mislead, else once the person has seen
//! where it really goes, as a link in a message does.

mod sections;
mod words;

use ore_calendar::event::EventId;
use ore_core::document::{Href, LinkCheck};
use ore_ui::widgets::LinkCheckDialog;
use ore_ui::{Scheme, space};
use rune::{El, ScrollSpec, Tx, col};
use rune_kit::{Placement, popover};

use crate::actions::Actions;
use crate::drawn::Drawn;
use crate::look::Look;
use crate::{CalendarHalf, CalendarHost};

use sections::Details;

/// The details' key; their parts are keyed under it (`calendar-details-join`).
pub(crate) const KEY: &str = "calendar-details";
/// How wide they are: room for a meeting's title on two lines and its guests' names.
const WIDTH: f32 = 40.0 * space::GRID;

/// Which way an event's details hang from where the page draws it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Hang {
    /// Beside it, on its right where there is room, else on its left: from an event narrow enough
    /// to leave room on one side.
    Beside,
    /// Under it, else over it: from an event about as wide as the page.
    Under,
}

/// Where the details hang as the page is drawn: from the element keyed `key`, `hang` from it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Anchor {
    key: String,
    hang: Hang,
}

impl CalendarHalf {
    /// Notes that the page drew event `id` as the element keyed `key`: its details, when they show,
    /// hang from the first place the page draws it, `hang` from there.
    pub(crate) fn hang_details(&self, id: &EventId, key: &str, hang: Hang) {
        if self.browsing.details() != Some(id) {
            return;
        }
        let mut anchor = self.details_anchor.borrow_mut();
        if anchor.is_none() {
            *anchor = Some(Anchor { key: key.to_owned(), hang });
        }
    }
}

/// The details of the event whose details show, hanging from where the page drew it: none while
/// it drew none of it, as a month that folds a crowded day away.
pub(crate) fn popover<H: CalendarHost>(host: &H, drawn: &Drawn, scheme: &Scheme, layer: &mut Vec<El>) {
    let half = host.calendar_half();
    let Some(id) = half.browsing.details() else { return };
    let Some(anchor) = half.details_anchor.take() else { return };
    let Some(occurrence) = drawn.find(id) else { return };
    let k = &scheme.kit;
    let store = host.calendars();
    let calendar = store.calendar(occurrence.event.calendar);
    let look = Look::new(occurrence, store, half.zone(), half.now(), true, k.dark);
    let actions = calendar.map(|calendar| Actions::new(occurrence, calendar));
    let details = Details { host, occurrence, calendar, look, actions, zone: half.zone(), scheme };
    let body = col()
        .key(format!("{KEY}-body"))
        .w_full()
        .shrink()
        .min_h(0.0)
        .padding(space::MD)
        .gap(space::MD)
        .scroll(ScrollSpec::default())
        .children(details.sections());
    let mut surface = col()
        .key(KEY)
        .w(WIDTH)
        .min_h(0.0)
        .role("dialog")
        .label(details.look.title.clone())
        .on_escape(|host: &mut H, _: &mut Tx| {
            host.calendar_half_mut().browsing_mut().close_details();
        })
        .child(body);
    if let Some(footer) = details.footer() {
        surface = surface.child(footer);
    }
    let placement = match anchor.hang {
        Hang::Beside => Placement::RightStart,
        Hang::Under => Placement::BottomStart,
    };
    let surface = popover::raised(k, surface.clip_rounded(k.radius.lg), k.radius.lg);
    layer.push(popover::anchored(k, surface, &anchor.key, placement, space::XS));
}

/// The person pressed a link in the details to `href`, where each link to it reads as one of
/// `shown`: it opens, or waits for their word when something about it could mislead them.
pub(crate) fn press<'t, H: CalendarHost>(
    host: &mut H,
    href: &Href,
    shown: impl IntoIterator<Item = &'t str>,
    tx: &mut Tx,
) {
    match LinkCheck::of(href, shown) {
        None => host.open_link(href, tx),
        Some(check) => host.calendar_half_mut().link_check = Some(check),
    }
}

/// The question whether to open a link from the details, while one waits for the person's word.
pub(crate) fn link_dialog<H: CalendarHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) {
    let Some(check) = &host.calendar_half().link_check else { return };
    let dialog = LinkCheckDialog {
        key: "calendar-link",
        address: check.href().as_str(),
        host: check.href().host_range(),
        reasons: check.reasons(),
    };
    dialog.build(&scheme.kit, open_checked::<H>, |host: &mut H| host.calendar_half_mut().link_check = None, layer);
}

/// Opens the link the person was asked about, as they said to.
fn open_checked<H: CalendarHost>(host: &mut H, tx: &mut Tx) {
    if let Some(check) = host.calendar_half_mut().link_check.take() {
        host.open_link(check.href(), tx);
    }
}

#[cfg(test)]
mod tests;
