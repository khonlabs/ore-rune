//! The menu on an event, where the person secondary-presses it: what the Event menu offers, for
//! that event, which is picked as the menu opens.

use ore_calendar::event::{EventId, Response};
use ore_ui::Scheme;
use rune::{El, PointerPress, Tx, el};
use rune_kit::MenuItem;

use crate::CalendarHost;
use crate::actions::{self, Actions};

/// The menu's key; its items are keyed under it (`calendar-event-menu-delete`).
const KEY: &str = "calendar-event-menu";

/// The menu open on an event, where the person pressed.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct EventMenu {
    id: EventId,
    at: PointerPress,
}

/// Opens event `id`'s menu at `at`, the event picked, its details closed for the menu.
pub(crate) fn open<H: CalendarHost>(host: &mut H, id: EventId, at: PointerPress) {
    let half = host.calendar_half_mut();
    half.browsing_mut().pick(Some(id.clone()));
    half.event_menu = Some(EventMenu { id, at });
}

/// Closes the menu once its event is out of sight: gone, or its calendar's events hidden
/// ([`crate::follow`]).
pub(crate) fn follow<H: CalendarHost>(host: &mut H) {
    let half = host.calendar_half();
    if half.event_menu.as_ref().is_some_and(|open| !crate::shows(host.calendars(), &open.id)) {
        host.calendar_half_mut().event_menu = None;
    }
}

/// The menu open on an event, over the window: nothing once its event is gone.
pub(crate) fn overlay<H: CalendarHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) {
    let Some(open) = &host.calendar_half().event_menu else { return };
    let Some(can) = Actions::of(host.calendars(), &open.id) else { return };
    let id = open.id.clone();
    let open_details = item("Open", "open", &id, |host: &mut H, id| {
        host.calendar_half_mut().browsing_mut().open(id.clone());
    });
    let mut menu = rune_kit::context_menu(KEY, el(), Some(open.at)).label("Event").item(open_details);
    if can.may_edit {
        menu = menu.item(item("Edit", "edit", &id, |host: &mut H, id| {
            actions::edit(host, id);
        }));
    }
    if can.may_duplicate {
        menu = menu.item(item("Duplicate", "duplicate", &id, |host: &mut H, id| {
            actions::duplicate(host, id);
        }));
    }
    if can.call.is_some() {
        menu = menu.item(item_tx("Join Video Call", "join", &id, |host: &mut H, id, tx| {
            actions::join(host, id, tx);
        }));
    }
    if can.email.is_some() {
        menu = menu.item(item("Email Guests…", "email", &id, |host: &mut H, id| {
            actions::email_guests(host, id);
        }));
    }
    if let Some(answer) = can.answer {
        menu = menu.separator();
        for (title, name, response) in [
            ("Accept", "accept", Response::Accepted),
            ("Maybe", "maybe", Response::Tentative),
            ("Decline", "decline", Response::Declined),
        ] {
            let answers = item(title, name, &id, move |host: &mut H, id| {
                actions::respond(host, id, response);
            });
            menu = menu.item(answers.checked(answer == response));
        }
    }
    if can.may_delete {
        let delete = item("Delete Event", "delete", &id, |host: &mut H, id| {
            actions::delete(host, id);
        });
        menu = menu.separator().item(delete.danger(true));
    }
    menu.on_close(close::<H>).build_overlay(&scheme.kit, layer);
}

/// An item reading `title`, keyed `name` under the menu, that closes it and does `does` with event
/// `id`.
fn item<H: CalendarHost>(title: &str, name: &str, id: &EventId, does: impl Fn(&mut H, &EventId) + 'static) -> MenuItem {
    let id = id.clone();
    MenuItem::new(title).key(format!("{KEY}-{name}")).on_select(move |host: &mut H| {
        close(host);
        does(host, &id);
    })
}

/// [`item`], for what needs the window's transaction.
fn item_tx<H: CalendarHost>(
    title: &str,
    name: &str,
    id: &EventId,
    does: impl Fn(&mut H, &EventId, &mut Tx) + 'static,
) -> MenuItem {
    let id = id.clone();
    MenuItem::new(title).key(format!("{KEY}-{name}")).on_select_tx(move |host: &mut H, tx: &mut Tx| {
        close(host);
        does(host, &id, tx);
    })
}

fn close<H: CalendarHost>(host: &mut H) {
    host.calendar_half_mut().event_menu = None;
}

#[cfg(test)]
mod tests;
