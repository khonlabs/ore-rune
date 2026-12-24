//! What a page draws its events with: the calendars and the clock it reads them by, and the scheme
//! they are drawn in; and what the person does with an event the page drew. A press picks it and
//! opens its details, a secondary press picks it and opens its menu, a drag moves it or a copy of
//! it, and a screen reader offers what else may be done with it.

use jiff::Timestamp;
use jiff::tz::TimeZone;
use ore_calendar::event::EventId;
use ore_calendar::occurrence::Occurrence;
use ore_calendar::store::CalendarStore;
use ore_ui::Scheme;
use rune::{El, PointerPress, Tx};

use crate::details::Hang;
use crate::look::Look;
use crate::{CalendarHalf, CalendarHost, actions, dragging, event_menu};

mod spoken;

/// What a page draws its events with.
pub(crate) struct Pen<'a, H> {
    pub host: &'a H,
    pub half: &'a CalendarHalf,
    pub store: &'a CalendarStore,
    /// The zone events are read in: the person's.
    pub zone: &'a TimeZone,
    pub scheme: &'a Scheme,
}

impl<'a, H: CalendarHost> Pen<'a, H> {
    pub(crate) fn new(host: &'a H, scheme: &'a Scheme) -> Self {
        let half = host.calendar_half();
        Self { host, half, store: host.calendars(), zone: half.zone(), scheme }
    }

    /// How `occurrence` looks: picked while it is the event picked, and faded once it has ended,
    /// while the person dims past events.
    pub(crate) fn look(&self, occurrence: &Occurrence) -> Look {
        let picked = self.half.picked().is_some_and(|id| occurrence.is(id));
        let faded_before: Option<Timestamp> = self.host.calendar_choices().dim_past.then(|| self.half.now());
        Look::new(occurrence, self.store, self.zone, faded_before, picked, self.scheme)
    }

    /// How the ghost of an event looks, where a drag would land it: picked.
    pub(crate) fn ghost_look(&self, ghost: &Occurrence) -> Look {
        Look { picked: true, ..self.look(ghost) }
    }

    /// `chip`, drawn as the element keyed `key` for `occurrence`, whose details hang `hang` from
    /// there: in the person's hands, faint while they drag it.
    pub(crate) fn drawn(&self, chip: El, occurrence: &Occurrence, look: &Look, key: &str, hang: Hang) -> El {
        let id = occurrence.id();
        self.half.drew(&id, key, hang);
        let mut chip = presses::<H>(chip.checked(look.picked), id.clone());
        chip = spoken::offered::<H>(chip, occurrence, self.store, self.zone);
        if self.half.dragging.holds(&id) {
            chip = dragging::held(chip);
        }
        if actions::may_move(occurrence, self.store) {
            chip = dragging::movable::<H>(chip, id);
        }
        chip
    }
}

/// `el`, event `id`'s chip or a part of it with a drag of its own: pressed, it picks the event and
/// opens its details; secondary-pressed, its menu.
pub(crate) fn presses<H: CalendarHost>(el: El, id: EventId) -> El {
    let menu = id.clone();
    el.on_press(move |host: &mut H| host.calendar_half_mut().browsing_mut().open(id.clone())).on_secondary_press(
        move |host: &mut H, at: PointerPress, _: &mut Tx| {
            event_menu::open(host, menu.clone(), at);
        },
    )
}
