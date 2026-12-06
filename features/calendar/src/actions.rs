//! What may be done with an event, wherever it is offered: under its details, from the Event menu
//! and its keys, and from the menu on the event itself. One place decides what the person may do,
//! by its calendar's rules ([`Permissions`]), and does it: join its call, email its guests, answer
//! its invitation, delete it.

use ore_calendar::calendar::Calendar;
use ore_calendar::event::{Attendee, EventId, Response};
use ore_calendar::occurrence::Occurrence;
use ore_calendar::permissions::Permissions;
use ore_calendar::store::CalendarStore;
use ore_core::document::Href;
use ore_core::{Address, Prefill};
use rune::Tx;

use crate::asking::{self, Pending};
use crate::{CalendarHost, details};

/// What may be done with an event now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Actions {
    id: EventId,
    /// Its video call's address, to join it: none where it has none, or only its free and busy
    /// times can be read.
    pub call: Option<Href>,
    /// A message to its guests: none where it has none, or only its free and busy times can be
    /// read.
    pub email: Option<Prefill>,
    /// The person's answer to its invitation, while they may answer it: awaited until they do.
    pub answer: Option<Response>,
    pub may_delete: bool,
    /// It is one of a series: a change asks which of its events it reaches.
    repeats: bool,
    /// The person organizes it for guests, who could be emailed about a change.
    hosting: bool,
}

impl Actions {
    /// What may be done with event `id`: none when it is no longer in the calendar.
    pub(crate) fn of(store: &CalendarStore, id: &EventId) -> Option<Self> {
        let occurrence = store.occurrence(id)?;
        let calendar = store.calendar(occurrence.event.calendar)?;
        Some(Self::new(&occurrence, calendar))
    }

    /// What may be done with `occurrence`, on `calendar`.
    pub(crate) fn new(occurrence: &Occurrence, calendar: &Calendar) -> Self {
        let event = &occurrence.event;
        let may = Permissions::of(event, calendar);
        let readable = may.see_details;
        let call = event.conference.as_ref().and_then(|conference| conference.video_link()).and_then(Href::parse);
        let has_guests = event.guests().next().is_some();
        let email = (readable && has_guests).then(|| Prefill {
            to: event.guests().map(address).collect(),
            subject: event.title.clone(),
            account: Some(calendar.account),
            ..Prefill::default()
        });
        Self {
            id: occurrence.id(),
            call: call.filter(|_| readable),
            email,
            answer: event.my_response().filter(|_| may.respond),
            may_delete: may.delete,
            repeats: event.is_recurring(),
            hosting: event.is_organizer() && has_guests,
        }
    }

    /// What answering `response` asks first: none while the person may not answer.
    fn responding(&self, response: Response) -> Option<asking::Event> {
        self.answer?;
        let pending = Pending::Respond(self.id.clone(), response);
        Some(asking::Event::Start { pending, repeats: self.repeats, guests: false })
    }

    /// What deleting it asks first: none while the person may not delete it.
    fn deleting(&self) -> Option<asking::Event> {
        let pending = Pending::Delete(self.id.clone());
        self.may_delete.then_some(asking::Event::Start { pending, repeats: self.repeats, guests: self.hosting })
    }
}

/// Answers the invitation to event `id` with `response`, once the person has said which of a
/// series' events the answer goes to. False when they may not answer it.
pub(crate) fn respond<H: CalendarHost>(host: &mut H, id: &EventId, response: Response) -> bool {
    let start = Actions::of(host.calendars(), id).and_then(|actions| actions.responding(response));
    ask(host, start)
}

/// Deletes event `id`, once the person has said which of a series' events go, and whether its
/// guests hear of it. False when they may not delete it.
pub(crate) fn delete<H: CalendarHost>(host: &mut H, id: &EventId) -> bool {
    let start = Actions::of(host.calendars(), id).and_then(|actions| actions.deleting());
    ask(host, start)
}

/// Joins event `id`'s video call: opens its address, once the person has seen where it really goes
/// should something about it mislead. False when it has none they may read.
pub(crate) fn join<H: CalendarHost>(host: &mut H, id: &EventId, tx: &mut Tx) -> bool {
    let Some(call) = Actions::of(host.calendars(), id).and_then(|actions| actions.call) else { return false };
    details::press(host, &call, [], tx);
    true
}

/// Opens a message to event `id`'s guests, from its account, about it; its details close for the
/// composer. False when it has none they may read.
pub(crate) fn email_guests<H: CalendarHost>(host: &mut H, id: &EventId) -> bool {
    let Some(prefill) = Actions::of(host.calendars(), id).and_then(|actions| actions.email) else { return false };
    host.calendar_half_mut().browsing_mut().close_details();
    host.write(prefill);
    true
}

/// Starts asking about a change, when there is one to make.
fn ask<H: CalendarHost>(host: &mut H, start: Option<asking::Event>) -> bool {
    let Some(start) = start else { return false };
    asking::act(host, start);
    true
}

/// A guest as an address to write to.
pub(crate) fn address(person: &Attendee) -> Address {
    Address::new(person.name.clone().unwrap_or_default(), person.email.clone())
}

#[cfg(test)]
mod tests;
