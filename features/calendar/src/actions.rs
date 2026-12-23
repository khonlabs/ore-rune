//! What may be done with an event, wherever it is offered: under its details, from the Event menu
//! and its keys, and from the menu on the event itself. One place decides what the person may do,
//! by its calendar's rules ([`Permissions`]), and does it: edit it, duplicate it, join its call,
//! email its guests, answer its invitation, move it, delete it. A new event starts here too.

use jiff::Timestamp;
use jiff::tz::TimeZone;
use ore_calendar::change::EventChanges;
use ore_calendar::draft::{Draft, Save};
use ore_calendar::event::{Attendee, Conference, EventId, Response};
use ore_calendar::moving;
use ore_calendar::occurrence::Occurrence;
use ore_calendar::permissions::Permissions;
use ore_calendar::store::CalendarStore;
use ore_calendar::time::EventTime;
use ore_core::document::Href;
use ore_core::{Address, Prefill};
use rune::Tx;

use crate::asking::{self, Pending};
use crate::{CalendarHost, details, editor};

/// What may be done with an event now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Actions {
    id: EventId,
    time: EventTime,
    /// Its video call's address, to join it: none where it has none, or only its free and busy
    /// times can be read.
    pub call: Option<Href>,
    /// A message to its guests: none where it has none, or only its free and busy times can be
    /// read.
    pub email: Option<Prefill>,
    /// The person's answer to its invitation, while they may answer it: awaited until they do.
    pub answer: Option<Response>,
    /// It opens in the editor: the person may change what it is, or at least their own settings
    /// for it (its colour, their reminders).
    pub may_edit: bool,
    /// A copy of it can be made: its details can be read, and there is a calendar to put it on.
    pub may_duplicate: bool,
    pub may_delete: bool,
    /// It moves to another time, and its end does: the person may change what it is.
    pub may_move: bool,
    /// It is one of a series: a change asks which of its events it reaches.
    repeats: bool,
    /// The person organizes it for guests, who could be emailed about a change.
    hosting: bool,
}

impl Actions {
    /// What may be done with event `id`: none when it is no longer in the calendar.
    pub(crate) fn of(store: &CalendarStore, id: &EventId) -> Option<Self> {
        Self::new(&store.occurrence(id)?, store)
    }

    /// What may be done with `occurrence`: none when its calendar is gone.
    pub(crate) fn new(occurrence: &Occurrence, store: &CalendarStore) -> Option<Self> {
        let event = &occurrence.event;
        let calendar = store.calendar(event.calendar)?;
        let may = Permissions::of(event, calendar);
        let readable = may.see_details;
        let call = event.conference.as_ref().and_then(Conference::video_link);
        let has_guests = event.guests().next().is_some();
        let email = (readable && has_guests).then(|| Prefill {
            to: event.guests().map(address).collect(),
            subject: event.title.clone(),
            account: Some(calendar.account),
            ..Prefill::default()
        });
        Some(Self {
            id: occurrence.id(),
            time: occurrence.time.clone(),
            call: call.filter(|_| readable),
            email,
            answer: event.my_response().filter(|_| may.respond),
            may_edit: edits(&may),
            may_duplicate: readable && store.default_calendar().is_some(),
            may_delete: may.delete,
            may_move: moves(&may),
            repeats: event.is_recurring(),
            hosting: event.is_organizer() && has_guests,
        })
    }

    /// What answering `response` asks first: none while the person may not answer.
    fn responding(&self, response: Response) -> Option<asking::Event> {
        self.answer?;
        let pending = Pending::Respond(self.id.clone(), response);
        Some(asking::Event::Start { pending, repeats: self.repeats, guests: false })
    }

    /// What moving it to `time` asks first: none while the person may not move it.
    fn rescheduling(&self, time: EventTime) -> Option<asking::Event> {
        let changes = EventChanges { time: Some(time), ..EventChanges::default() };
        let (occurrence, seen) = (self.id.clone(), self.time.clone());
        let pending = Pending::Save(Save::Update { occurrence, seen, changes: Box::new(changes) });
        self.may_move.then_some(asking::Event::Start { pending, repeats: self.repeats, guests: self.hosting })
    }

    /// What deleting it asks first: none while the person may not delete it.
    fn deleting(&self) -> Option<asking::Event> {
        let pending = Pending::Delete(self.id.clone());
        self.may_delete.then_some(asking::Event::Start { pending, repeats: self.repeats, guests: self.hosting })
    }
}

/// Whether `occurrence` moves to another time, and its end does, by dragging it or from the
/// keyboard.
pub(crate) fn may_move(occurrence: &Occurrence, store: &CalendarStore) -> bool {
    let calendar = store.calendar(occurrence.event.calendar);
    calendar.is_some_and(|calendar| moves(&Permissions::of(&occurrence.event, calendar)))
}

/// Whether a copy of `occurrence` can be made, as ⌥-dragging it makes one.
pub(crate) fn may_copy(occurrence: &Occurrence, store: &CalendarStore) -> bool {
    Actions::new(occurrence, store).is_some_and(|actions| actions.may_duplicate)
}

/// An event moves while the person may change what it is.
fn moves(may: &Permissions) -> bool {
    may.edit_details
}

/// An event opens in the editor while the person may change what it is, or at least their own
/// settings for it (its colour, their reminders).
pub(crate) fn edits(may: &Permissions) -> bool {
    may.edit_details || may.change_own_settings
}

/// Opens a new event in the editor on the day the page is on, at the next half hour today and at
/// 09:00 another day, on the calendar new events go on. False when there is no calendar to put one
/// on.
pub(crate) fn new_event<H: CalendarHost>(host: &mut H) -> bool {
    let half = host.calendar_half();
    let day = half.browsing().anchor();
    let draft = Draft::new_on(host.calendars(), day, half.now(), half.zone(), &mut || host.random());
    open(host, draft)
}

/// Opens a new event at `time` in the quick editor, on the calendar new events go on, as drawing
/// one does. False when there is no calendar to put one on.
pub(crate) fn quick_event_at<H: CalendarHost>(host: &mut H, time: EventTime) -> bool {
    let draft = Draft::new_at(host.calendars(), time, &mut || host.random());
    open_quick(host, draft)
}

/// Opens a new event from `start` in the quick editor, as long as its account's events usually
/// are, on the calendar new events go on, as a press on an empty hour does. False when there is no
/// calendar to put one on.
pub(crate) fn quick_event_from<H: CalendarHost>(host: &mut H, start: Timestamp) -> bool {
    let draft = Draft::new_from(host.calendars(), start, host.calendar_half().zone(), &mut || host.random());
    open_quick(host, draft)
}

/// Opens event `id` in the editor. False when the person may change nothing about it, or the
/// editor is open on it already.
pub(crate) fn edit<H: CalendarHost>(host: &mut H, id: &EventId) -> bool {
    let store = host.calendars();
    let editing = host.calendar_half().editor.edits(id);
    let may = !editing && Actions::of(store, id).is_some_and(|actions| actions.may_edit);
    let draft = store.occurrence(id).filter(|_| may).map(|occurrence| Draft::of(&occurrence));
    open(host, draft)
}

/// Opens a copy of event `id` in the editor, to add once the person has looked it over. False when
/// no copy can be made.
pub(crate) fn duplicate<H: CalendarHost>(host: &mut H, id: &EventId) -> bool {
    let store = host.calendars();
    let may = Actions::of(store, id).is_some_and(|actions| actions.may_duplicate);
    let occurrence = store.occurrence(id).filter(|_| may);
    let draft = occurrence.and_then(|occurrence| Draft::duplicate(&occurrence, store, &mut || host.random()));
    open(host, draft)
}

/// Adds a copy of event `id` at `time`, as ⌥-dragging it does, once the person has said whether
/// its guests hear of it. False when no copy can be made.
pub(crate) fn copy_to<H: CalendarHost>(host: &mut H, id: &EventId, time: EventTime) -> bool {
    let store = host.calendars();
    let may = Actions::of(store, id).is_some_and(|actions| actions.may_duplicate);
    let Some(occurrence) = store.occurrence(id).filter(|_| may) else { return false };
    let moved = Occurrence { time, ..occurrence };
    let Some(draft) = Draft::duplicate(&moved, store, &mut || host.random()) else { return false };
    asking::act(host, asking::Event::saving(draft));
    true
}

/// Opens `draft` in the editor, when there is one.
fn open<H: CalendarHost>(host: &mut H, draft: Option<Draft>) -> bool {
    let Some(draft) = draft else { return false };
    editor::open(host, draft);
    true
}

/// Opens `draft` in the quick editor, when there is one.
fn open_quick<H: CalendarHost>(host: &mut H, draft: Option<Draft>) -> bool {
    let Some(draft) = draft else { return false };
    editor::open_quick(host, draft);
    true
}

/// Answers the invitation to event `id` with `response`, once the person has said which of a
/// series' events the answer goes to. False when they may not answer it.
pub(crate) fn respond<H: CalendarHost>(host: &mut H, id: &EventId, response: Response) -> bool {
    let start = Actions::of(host.calendars(), id).and_then(|actions| actions.responding(response));
    ask(host, start)
}

/// Moves event `id` to `time`, once the person has said which of a series' events go with it, and
/// whether its guests hear of it. False when they may not move it, or it is at that time already.
pub(crate) fn reschedule<H: CalendarHost>(host: &mut H, id: &EventId, time: EventTime) -> bool {
    let store = host.calendars();
    let moves = store.occurrence(id).is_some_and(|occurrence| occurrence.time != time);
    let start = Actions::of(store, id).filter(|_| moves).and_then(|actions| actions.rescheduling(time));
    ask(host, start)
}

/// Moves event `id` `days` days and `minutes` minutes on (back, when negative), as dragging it
/// would, through the same questions. False when it doesn't move so ([`nudged`]).
pub(crate) fn nudge<H: CalendarHost>(host: &mut H, id: &EventId, days: i32, minutes: i32) -> bool {
    let time = nudged(host.calendars(), id, days, minutes, host.calendar_half().zone());
    time.is_some_and(|time| reschedule(host, id, time))
}

/// The time event `id` would take moved `days` days and `minutes` minutes on, on the clocks of
/// `zone`: none when it is gone, the person may not move it, or that doesn't move it, as minutes
/// alone don't move an event of whole days.
pub(crate) fn nudged(
    store: &CalendarStore,
    id: &EventId,
    days: i32,
    minutes: i32,
    zone: &TimeZone,
) -> Option<EventTime> {
    nudged_from(&store.occurrence(id)?, store, days, minutes, zone)
}

/// The time `occurrence` would take moved `days` days and `minutes` minutes on, as [`nudged`].
pub(crate) fn nudged_from(
    occurrence: &Occurrence,
    store: &CalendarStore,
    days: i32,
    minutes: i32,
    zone: &TimeZone,
) -> Option<EventTime> {
    let time = may_move(occurrence, store).then(|| moving::moved(&occurrence.time, days, minutes, zone));
    time.filter(|time| *time != occurrence.time)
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
