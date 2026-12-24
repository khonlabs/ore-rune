//! What a screen reader offers on an event besides opening it (VoiceOver's Actions on a Mac,
//! AT-SPI's actions on Linux), in place of dragging it: editing it, moving it a quarter hour or a
//! day, and deleting it, as far as the person may. Each picks the event first, as its menu does,
//! then goes as the Event menu and Option and an arrow key go, through the same questions.

use std::rc::Rc;

use jiff::tz::TimeZone;
use ore_calendar::event::EventId;
use ore_calendar::moving;
use ore_calendar::occurrence::Occurrence;
use ore_calendar::permissions::Permissions;
use ore_calendar::store::CalendarStore;
use rune::El;

use crate::CalendarHost;
use crate::actions;
use crate::keys::Nudge;

/// `chip`, `occurrence`'s, offering what the person may do with it, read on the clocks of `zone`.
pub(super) fn offered<H: CalendarHost>(
    mut chip: El,
    occurrence: &Occurrence,
    store: &CalendarStore,
    zone: &TimeZone,
) -> El {
    let Some(calendar) = store.calendar(occurrence.event.calendar) else { return chip };
    let may = Permissions::of(&occurrence.event, calendar);
    let id = Rc::new(occurrence.id());
    if actions::edits(&may) {
        chip = offer(chip, "edit", "Edit", &id, |host: &mut H, id| {
            actions::edit(host, id);
        });
    }
    // Only the steps that move it: an event of whole days moves by days alone.
    let moves = |nudge: &Nudge| {
        let (days, minutes) = nudge.by();
        actions::moves(&may) && moving::moved(&occurrence.time, days, minutes, zone) != occurrence.time
    };
    for nudge in Nudge::ALL.into_iter().filter(moves) {
        let (days, minutes) = nudge.by();
        chip = offer(chip, nudge.name(), nudge.title(), &id, move |host: &mut H, id| {
            actions::nudge(host, id, days, minutes);
        });
    }
    if may.delete {
        chip = offer(chip, "delete", "Delete", &id, |host: &mut H, id| {
            actions::delete(host, id);
        });
    }
    chip
}

/// `chip` offering `title`, named `name`, which picks event `id` and does `does` with it.
fn offer<H: CalendarHost>(
    chip: El,
    name: &str,
    title: &str,
    id: &Rc<EventId>,
    does: impl Fn(&mut H, &EventId) + 'static,
) -> El {
    let id = Rc::clone(id);
    chip.a11y_action(name, title, move |host: &mut H, _| {
        host.calendar_half_mut().browsing_mut().pick(Some((*id).clone()));
        does(host, &id);
    })
}

#[cfg(test)]
mod tests;
