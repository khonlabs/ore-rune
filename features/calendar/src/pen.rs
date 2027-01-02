//! What a page draws its events with: the calendars and the clock it reads them by, and the scheme
//! they are drawn in; and what the person does with an event the page drew. A press picks it and
//! opens its details, a secondary press picks it and opens its menu, a drag moves it or a copy of
//! it, and a screen reader offers what else may be done with it.
//!
//! A page draws its events a part at a time, a day or a week, and keeps each part drawn until what it
//! was drawn by changes ([`Pen::draws`]): a press, a minute going by or a drag leaves the rest of the
//! page as it is.

use jiff::Timestamp;
use jiff::tz::TimeZone;
use ore_calendar::event::EventId;
use ore_calendar::occurrence::Occurrence;
use ore_calendar::store::CalendarStore;
use ore_ui::Scheme;
use rune::{El, PointerPress, Tx};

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
        Look::new(occurrence, self.store, self.zone, self.faded_before(), picked, self.scheme)
    }

    /// How the ghost of an event looks, where a drag would land it: picked.
    pub(crate) fn ghost_look(&self, ghost: &Occurrence) -> Look {
        Look { picked: true, ..self.look(ghost) }
    }

    /// What `occurrences`, a part of the page's, are drawn by: [`rune::memo`] keeps them drawn while it
    /// stays the same.
    pub(crate) fn draws<'o>(&'o self, occurrences: impl IntoIterator<Item = &'o Occurrence>) -> DrawnBy<'o> {
        let events: Vec<&Occurrence> = occurrences.into_iter().collect();
        let place = |id: Option<&EventId>| events.iter().position(|event| id.is_some_and(|id| event.is(id)));
        let has_faded = |event: &&&Occurrence| self.faded_before().is_some_and(|now| event.has_ended(now, self.zone));
        DrawnBy {
            calendars: self.store.calendars_revision(),
            zone: self.zone.iana_name(),
            scheme: self.scheme,
            picked: place(self.half.picked()),
            held: place(self.half.dragging.held()),
            faded: events.iter().filter(has_faded).count(),
            events,
        }
    }

    /// When events fade that ended by then: now, while the person dims past events.
    fn faded_before(&self) -> Option<Timestamp> {
        self.host.calendar_choices().dim_past.then(|| self.half.now())
    }

    /// `chip`, drawn for `occurrence`: in the person's hands, faint while they drag it.
    pub(crate) fn drawn(&self, chip: El, occurrence: &Occurrence, look: &Look) -> El {
        let id = occurrence.id();
        let mut chip = presses::<H>(chip.checked(look.picked), id.clone());
        chip = spoken::offered::<H>(chip, &id, &occurrence.time, &look.may);
        if self.half.dragging.held() == Some(&id) {
            chip = dragging::held(chip);
        }
        if actions::moves(&look.may) {
            chip = dragging::movable::<H>(chip, id);
        }
        chip
    }
}

/// What some of a page's events are drawn by. Of what happens to one event it holds only what happens
/// to one of these: an event on another part of the page that changes, or is picked, is nothing to
/// this one.
#[derive(Hash)]
pub(crate) struct DrawnBy<'a> {
    events: Vec<&'a Occurrence>,
    /// The calendars they are on, which colour and name them, by their revision.
    calendars: u64,
    zone: Option<&'a str>,
    scheme: &'a Scheme,
    /// The place among them of the one picked.
    picked: Option<usize>,
    /// The place among them of the one being dragged.
    held: Option<usize>,
    /// How many of them are faded, having ended.
    faded: usize,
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

#[cfg(test)]
mod tests;
