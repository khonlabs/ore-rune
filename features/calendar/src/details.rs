//! An event's details, hanging from it once the person picks it: when it happens and how it
//! repeats, how to join its call, where it is, who is coming, its notes and files, its calendar and
//! its reminders. Nothing lies under them: the page still answers presses, and one on another event
//! shows that one's instead, one on an empty hour lets go of the event. Escape closes them,
//! wherever the keyboard is, the event staying picked.
//!
//! A link in them opens at once when nothing about it could mislead, else once the person has seen
//! where it really goes, as a link in a message does.

mod sections;
pub(crate) mod words;

use ore_core::document::{Href, LinkCheck};
use ore_ui::widgets::LinkCheckDialog;
use ore_ui::{Scheme, space};
use rune::{El, ScrollSpec, Tx, col, el};
use rune_kit::{Kit, Placement, popover};

use crate::CalendarHost;
use crate::actions::Actions;
use crate::drawn::Drawn;
use crate::look::{Look, faded_before};
use crate::shown::Place;
use crate::when;

use sections::Details;

/// The details' key; their parts are keyed under it (`calendar-details-join`).
pub(crate) const KEY: &str = "calendar-details";
/// How wide they are: room for a meeting's title on two lines and its guests' names.
const WIDTH: f32 = 40.0 * space::GRID;
/// The key of the room of the window that what hangs from an event keeps to.
const ROOM: &str = "calendar-hanging-room";
/// How much of the window's foot is a notice's: a line of it, and the room under it.
pub(crate) const FOOT: f32 = 7.5 * space::GRID;

/// Which way an event's details hang from where the page draws it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Hang {
    /// Beside it, on its right where there is room, else on its left: from an event narrow enough
    /// to leave room on one side.
    Beside,
    /// Under it, else over it: from an event about as wide as the page.
    Under,
}

/// The details of the event whose details show, hanging from where the page drew it: none while
/// it drew none of it, as a month that folds a crowded day away.
pub(crate) fn popover<H: CalendarHost>(host: &H, drawn: &Drawn, scheme: &Scheme, layer: &mut Vec<El>) {
    let half = host.calendar_half();
    let Some(id) = half.browsing.details() else { return };
    let Some(place) = half.shown.borrow().place(half.browsing.page(), id).cloned() else { return };
    let Some(occurrence) = drawn.find(id) else { return };
    let k = &scheme.kit;
    let store = host.calendars();
    let calendar = store.calendar(occurrence.event.calendar);
    let look = Look::new(occurrence, store, half.zone(), faded_before(host), true, scheme);
    let actions = Actions::new(occurrence, store);
    let details = Details { host, occurrence, calendar, look, actions, zone: half.zone(), scheme };
    let anchor = place.key.clone();
    let body = col()
        // Keyed by their event, they start at their top for each event they show, and bring it into
        // view as they open on it: a notification or a search shows it wherever the page is scrolled.
        .key(format!("{KEY}-body-{}", when::event_key(id)))
        .on_mount(move |_: &mut H, tx: &mut Tx| tx.scroll_into_view(anchor.clone()))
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
    hang(k, surface, &place, layer);
}

/// Hangs `card` in `layer` from the event the page drew at `place`, above the window's foot, where
/// a notice of what was just done lies, with Undo: an event added in a sentence shows its details as
/// it says so.
pub(crate) fn hang(k: &Kit, card: El, place: &Place, layer: &mut Vec<El>) {
    let placement = match place.hang {
        Hang::Beside => Placement::RightStart,
        Hang::Under => Placement::BottomStart,
    };
    let card = popover::raised(k, card.clip_rounded(k.radius.lg), k.radius.lg);
    layer.push(el().key(ROOM).pin(Some(0.0), Some(0.0), Some(0.0), Some(FOOT)).a11y_hidden());
    layer.push(popover::anchored(k, card, &place.key, placement, space::XS).anchored_in(ROOM));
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
