//! An event as the person edits it before it is saved: a new one, a copy of another, or an
//! occurrence of one already there. The editor's rules live here, not in the view: what moving the
//! start does to the end and to a repeat, who joins the guest list with the first guest, what a
//! kind of event sets, which reminders a calendar's give way to. Saving turns the edit into the
//! change to make ([`Save`]), which the caller asks the person about and hands to the store.

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};

use crate::calendar::{Calendar, CalendarId};
use crate::change::EventChanges;
use crate::event::{
    Attendee, Availability, Conference, ConferenceStatus, Event, EventId, GuestPermissions, Kind, Reminders, Response,
    Visibility, new_event_id,
};
use crate::intent::{copy_of, new_event, owner};
use crate::notes::Notes;
use crate::occurrence::Occurrence;
use crate::permissions::Permissions;
use crate::store::CalendarStore;
use crate::time::EventTime;

mod finding;
mod guests;
mod kinds;
mod reminders;
mod when;

pub use guests::{GuestError, read_guests};
pub use kinds::{KindChoice, work_place_title};
pub use reminders::{added_minutes, reminder_choices};
pub use when::{Repeating, new_event_start};

/// An event being edited.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Draft {
    /// The event as it was when the editor opened: for an occurrence, its event at the
    /// occurrence's time; for a new event, as it was made.
    original: Event,
    /// The occurrence it edits; None for a new event.
    occurrence: Option<EventId>,
    /// The event as edited, its notes aside.
    event: Event,
    /// The notes as the person changes them.
    notes: Notes,
    /// The words of the original's notes: notes the person left alone stay as they were written.
    original_notes: String,
    /// The time the event had before it was made all-day, to give it back its time of day.
    timed: Option<EventTime>,
}

/// What saving a draft does. The event and its changes are boxed: a save waits in what the
/// person is asked, beside changes that carry only an id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Save {
    Create(Box<Event>),
    /// The occurrence edited by `changes`, as many of its series as the person chooses. `seen` is when
    /// it happened as they changed it.
    Update {
        occurrence: EventId,
        seen: EventTime,
        changes: Box<EventChanges>,
    },
    /// The event moved to another of its account's calendars, a series whole, edited on the way.
    Move {
        occurrence: EventId,
        seen: EventTime,
        to: CalendarId,
        changes: Box<EventChanges>,
    },
}

impl Draft {
    /// A draft of `event`, a new one ([`new_event`]) or a copy: saved, it is added.
    pub fn new(event: Event) -> Self {
        let notes = Notes::of(&event.details);
        let original_notes = notes.words().to_owned();
        Self { original: event.clone(), occurrence: None, event, original_notes, notes, timed: None }
    }

    /// A draft of a new event at `time` on the calendar new events go on; None without a calendar
    /// to put it on. `random` draws its id.
    pub fn new_at(store: &CalendarStore, time: EventTime, random: &mut impl FnMut() -> u128) -> Option<Self> {
        let calendar = store.default_calendar()?;
        Some(Self::new(new_event(calendar, time, random)))
    }

    /// A draft of a new event on `day` (read in `zone`), at the time [`new_event_start`] picks for
    /// it and as long as its account's events usually are; None without a calendar to put it on.
    pub fn new_on(
        store: &CalendarStore,
        day: jiff::civil::Date,
        now: Timestamp,
        zone: &TimeZone,
        random: &mut impl FnMut() -> u128,
    ) -> Option<Self> {
        Self::new_from(store, new_event_start(day, now, zone), zone, random)
    }

    /// A draft of a new event from `start`, written in `zone`, as long as its account's events
    /// usually are, on the calendar new events go on; None without a calendar to put it on.
    pub fn new_from(
        store: &CalendarStore,
        start: Timestamp,
        zone: &TimeZone,
        random: &mut impl FnMut() -> u128,
    ) -> Option<Self> {
        Self::new_at(store, usual_time(store, start, zone)?, random)
    }

    /// A draft of `occurrence`: its event at its own time.
    pub fn of(occurrence: &Occurrence) -> Self {
        let event = Event { time: occurrence.time.clone(), ..(*occurrence.event).clone() };
        Self { occurrence: Some(occurrence.id()), ..Self::new(event) }
    }

    /// A draft of a new event like `occurrence`, at its time: on its calendar when events can be
    /// added there, else on the calendar new events go on; None without one. The person organizes
    /// the copy; its guests are invited anew, and it gets a call of its own when the original had
    /// one ([`copy_of`]).
    pub fn duplicate(
        occurrence: &Occurrence,
        store: &CalendarStore,
        random: &mut impl FnMut() -> u128,
    ) -> Option<Self> {
        let source = &occurrence.event;
        let calendar = store
            .calendar(source.calendar)
            .filter(|calendar| calendar.is_writable() && !calendar.hidden)
            .or_else(|| store.default_calendar())?;
        let copy = copy_of(source, calendar, occurrence.time.clone(), random);
        let me = owner(calendar);
        // The person's own copy of the original is theirs only on the calendar it was on.
        let same_calendar = calendar.id == source.calendar;
        let mut attendees = copy
            .attendees
            .iter()
            .map(|attendee| match attendee.is_self && same_calendar {
                true => Attendee { response: Response::Accepted, organizer: true, comment: None, ..attendee.clone() },
                false => Attendee { is_self: false, organizer: false, ..attendee.clone() },
            })
            .collect();
        add_organizer(&mut attendees, calendar);
        Some(Self::new(Event { organizer: Some(me.clone()), creator: Some(me), attendees, ..copy }))
    }

    /// The event as edited, its notes aside: see [`notes`](Self::notes).
    pub fn event(&self) -> &Event {
        &self.event
    }

    /// The event as it was when the editor opened.
    pub fn original(&self) -> &Event {
        &self.original
    }

    /// The occurrence it edits; None for a new event.
    pub fn occurrence(&self) -> Option<&EventId> {
        self.occurrence.as_ref()
    }

    pub fn is_new(&self) -> bool {
        self.occurrence.is_none()
    }

    /// The notes as plain text.
    pub fn notes(&self) -> &str {
        self.notes.words()
    }

    pub fn set_title(&mut self, title: String) {
        self.event.title = title;
    }

    pub fn set_location(&mut self, location: String) {
        self.event.location = location;
    }

    pub fn set_notes(&mut self, notes: String) {
        self.notes.set_words(notes);
    }

    /// One of the calendar's event colours by its id in the palette; None for the calendar's own.
    pub fn set_color(&mut self, color: Option<String>) {
        self.event.color = color;
    }

    pub fn set_availability(&mut self, availability: Availability) {
        self.event.availability = availability;
    }

    pub fn set_visibility(&mut self, visibility: Visibility) {
        self.event.visibility = visibility;
    }

    /// Lets the guests do what `permissions` say. Guests who may change the event may also invite
    /// others and see who else comes, as Google Calendar has it: they could add them anyway.
    pub fn set_guest_permissions(&mut self, permissions: GuestPermissions) {
        let modify = permissions.can_modify;
        self.event.guest_permissions = GuestPermissions {
            can_modify: modify,
            can_invite_others: permissions.can_invite_others || modify,
            can_see_other_guests: permissions.can_see_other_guests || modify,
        };
    }

    /// The calendar the event is on as edited.
    pub fn calendar<'a>(&self, store: &'a CalendarStore) -> Option<&'a Calendar> {
        store.calendar(self.event.calendar)
    }

    /// The calendars the event may go on: any events can be added to, or for an event already
    /// there, those of its own account (an event moves only within its account).
    pub fn calendar_choices<'a>(&self, store: &'a CalendarStore) -> Vec<&'a Calendar> {
        let account = store.calendar(self.original.calendar).map(|calendar| calendar.account);
        let mut choices = store.writable_calendars();
        choices.retain(|calendar| self.is_new() || Some(calendar.account) == account);
        choices
    }

    /// Puts the event on `calendar`. A new event becomes the calendar owner's own, and an ordinary one
    /// where its kind isn't made: only a primary calendar has the others. A call still to be made goes
    /// when the calendar can't make one.
    pub fn set_calendar(&mut self, calendar: &Calendar) {
        self.event.calendar = calendar.id;
        if self.is_new() {
            let me = owner(calendar);
            self.event.organizer = Some(me.clone());
            self.event.creator = Some(me);
            self.event.attendees.retain(|attendee| !attendee.is_self);
            add_organizer(&mut self.event.attendees, calendar);
            if !calendar.primary && self.event.kind != Kind::Standard {
                self.take_kind(KindChoice::Event);
            }
        }
        let pending = self.event.conference.as_ref().is_some_and(|call| call.status == Some(ConferenceStatus::Pending));
        if pending && !calendar.can_add_google_meet() {
            self.event.conference = None;
        }
    }

    /// Whether the event has a call or can be given one.
    pub fn can_have_call(&self, store: &CalendarStore) -> bool {
        self.event.conference.is_some() || self.calendar(store).is_some_and(Calendar::can_add_google_meet)
    }

    /// Gives the event a video call, the one it had when the editor opened or a new Google Meet
    /// call, or takes its call off. `random` draws the id a new call is asked for under.
    pub fn set_call(&mut self, on: bool, random: &mut impl FnMut() -> u128) {
        self.event.conference = on.then(|| {
            self.original.conference.clone().unwrap_or_else(|| Conference::new_google_meet(new_event_id(random())))
        });
    }

    /// What the person may change: everything on a new event, else what the event's calendar
    /// allows on it as it was.
    pub fn permissions(&self, store: &CalendarStore) -> Permissions {
        if self.is_new() {
            return Permissions {
                edit_details: true,
                invite_guests: true,
                manage_guests: true,
                change_guest_permissions: true,
                delete: false,
                respond: false,
                change_own_settings: true,
                move_to_another_calendar: true,
                see_details: true,
            };
        }
        store
            .calendar(self.original.calendar)
            .map(|calendar| Permissions::of(&self.original, calendar))
            .unwrap_or_default()
    }

    /// Why the event's details can't be changed; None when they can.
    pub fn read_only_reason(&self, store: &CalendarStore) -> Option<&'static str> {
        if self.permissions(store).edit_details {
            return None;
        }
        let writable = store.calendar(self.original.calendar).is_some_and(Calendar::is_writable);
        Some(if !writable {
            "This calendar is read-only."
        } else if self.original.kind != Kind::Standard {
            "This kind of event is changed in Google Calendar."
        } else if self.original.locked {
            "This event is locked."
        } else {
            "Only the organizer can change this event. Your reminders and color are yours to change."
        })
    }

    /// The event as saving would leave it: with the notes the person changed, if they did, and each
    /// of its own reminders once, as one set to come the way and at the time another does adds
    /// nothing.
    pub fn edited(&self) -> Event {
        let mut event = self.event.clone();
        if self.notes.words() != self.original_notes {
            event.details = self.notes.write();
        }
        if let Reminders::Own(own) = &mut event.reminders {
            let mut kept = Vec::with_capacity(own.len());
            own.retain(|reminder| {
                let first = !kept.contains(reminder);
                kept.push(*reminder);
                first
            });
        }
        event
    }

    /// Whether the draft differs from the event as it was: closing it, or opening another, asks
    /// first.
    pub fn has_changes(&self) -> bool {
        let edited = self.edited();
        match self.is_new() {
            true => edited != self.original,
            false => {
                edited.calendar != self.original.calendar || !EventChanges::between(&self.original, &edited).is_empty()
            }
        }
    }

    /// Whether it can be saved: a new event always can, one already there once something changed.
    pub fn can_save(&self) -> bool {
        self.is_new() || self.has_changes()
    }

    /// Whether saving it changes one occurrence of a repeating event, whose person chooses which
    /// of the series' events the change reaches.
    pub fn changes_a_series(&self) -> bool {
        self.occurrence.as_ref().is_some_and(|id| id.instance.is_some())
    }

    /// Whether guests besides the person would hear of saving it, were they emailed: a new event's
    /// invitations; for an event the person organizes, a move, or a change to what, when or where
    /// it is or to who else comes, those taken off it among them.
    pub fn concerns_guests(&self) -> bool {
        let edited = self.edited();
        let has_guests = |event: &Event| event.guests().next().is_some();
        if self.is_new() {
            return has_guests(&edited);
        }
        let moved = edited.calendar != self.original.calendar;
        let changes = EventChanges::between(&self.original, &edited);
        self.original.is_organizer()
            && (has_guests(&edited) || has_guests(&self.original))
            && (moved || changes.concerns_guests())
    }

    /// The change saving makes.
    pub fn save(self) -> Save {
        let edited = self.edited();
        let Some(occurrence) = self.occurrence else { return Save::Create(Box::new(edited)) };
        let changes = Box::new(EventChanges::between(&self.original, &edited));
        let seen = self.original.time;
        match edited.calendar == self.original.calendar {
            true => Save::Update { occurrence, seen, changes },
            false => Save::Move { occurrence, seen, to: edited.calendar, changes },
        }
    }
}

/// Puts the owner of `calendar` at the head of a guest list that lacks them, as its organizer: an
/// event with guests lists the person too. Only a primary calendar names its owner, who may have
/// been invited before the event was theirs; and an owner alone is no list.
fn add_organizer(attendees: &mut Vec<Attendee>, calendar: &Calendar) {
    let Some(email) = owner(calendar).email.filter(|_| !attendees.iter().any(|attendee| attendee.is_self)) else {
        return;
    };
    attendees.retain(|attendee| !attendee.is(&email));
    if !attendees.is_empty() {
        let me = Attendee { response: Response::Accepted, is_self: true, organizer: true, ..Attendee::new(email) };
        attendees.insert(0, me);
    }
}

/// From `start`, written in `zone`, as long as events of the account new ones go on usually are;
/// None without a calendar to put one on.
pub fn usual_time(store: &CalendarStore, start: Timestamp, zone: &TimeZone) -> Option<EventTime> {
    let calendar = store.default_calendar()?;
    let minutes = store.settings(calendar.account).default_event_minutes;
    let end = start.saturating_add(SignedDuration::from_mins(minutes.into())).unwrap_or(start);
    Some(EventTime::timed(start, end, zone.iana_name()))
}

#[cfg(test)]
pub(crate) mod tests;
