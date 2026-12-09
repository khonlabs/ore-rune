//! Changes the person asks for, in their terms: an event added, edited, deleted or moved to another
//! calendar, an invitation answered, a calendar shown otherwise or taken off its account's list.
//! The store turns each into
//! requests to the calendars' services ([`CalendarStore::apply`](crate::CalendarStore::apply)); an
//! edit to a repeating event reaches the instances the person chose: this one, this one and those
//! after it, or all of them.

use std::fmt;

use jiff::civil::Date;
use jiff::tz::TimeZone;
use ore_core::AccountId;

use crate::calendar::{Calendar, CalendarId};
use crate::change::{CalendarListChange, EventChanges, RecurrenceChange};
use crate::event::{Attendee, Conference, Event, EventId, Person, Response, Series, new_event_id};
use crate::recurrence::Recurrence;
use crate::request::{RequestId, Work};
use crate::time::{EventTime, InstanceStart};

/// Which instances of a repeating event a change reaches. A single event is changed whole, whatever
/// the scope.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    ThisEvent,
    /// This instance and those after it: the series ends before it, and a new one carries on from
    /// it. At the series' first instance it is the whole series.
    ThisAndFollowing,
    AllEvents,
}

/// A change the person asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CalendarIntent {
    /// Add `event`, under the id it was made with ([`new_event_id`]).
    Create {
        event: Box<Event>,
        notify: bool,
    },
    /// Edit the occurrence `occurrence` names, or as many of its series as `scope` says.
    Update {
        occurrence: EventId,
        scope: Scope,
        changes: EventChanges,
        notify: bool,
    },
    Delete {
        occurrence: EventId,
        scope: Scope,
        notify: bool,
    },
    /// Move the event, a series whole, to another calendar of its account, edited on the way by
    /// `changes` (which may be empty) as an edit to all of a series' events.
    Move {
        occurrence: EventId,
        to: CalendarId,
        changes: EventChanges,
        notify: bool,
    },
    /// Answer the invitation to an instance, or to a whole series under the series' id.
    Respond {
        target: EventId,
        response: Response,
        comment: Option<String>,
    },
    /// Change how a calendar shows in its account's list.
    ChangeCalendar {
        calendar: CalendarId,
        change: CalendarListChange,
    },
    /// Take someone else's calendar off its account's list ([`Calendar::is_removable`]).
    RemoveCalendar {
        calendar: CalendarId,
    },
}

/// What a change did, as the person is told of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notice {
    Added,
    /// Only its time changed.
    Moved,
    Changed,
    /// A series split: this event and those after it changed.
    EventsChanged,
    Deleted,
    /// This event and those after it deleted.
    EventsDeleted,
    MovedTo(CalendarId),
    /// A calendar taken off its account's list.
    CalendarRemoved,
}

/// What an intent did: what the person is told, and the requests it queued, to take back with
/// [`CalendarStore::undo`](crate::CalendarStore::undo).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    /// None for a change that shows for itself (an answer, a calendar shown otherwise).
    pub notice: Option<Notice>,
    /// The account whose calendars it changed: a change reaches one account's, never two.
    pub account: AccountId,
    pub(crate) steps: Vec<Step>,
}

/// A request a change queued, and what takes it back once its service has it: none when nothing
/// would put things back as they were, or when guests were told of it by email.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Step {
    pub request: RequestId,
    pub reversal: Option<Work>,
}

impl Change {
    /// The requests it queued, in the order they go.
    pub fn requests(&self) -> impl Iterator<Item = RequestId> + '_ {
        self.steps.iter().map(|step| step.request)
    }
}

/// Why an intent changed nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IntentError {
    /// The event or calendar isn't here: deleted meanwhile.
    NotFound,
    /// The calendar is one the person can only read.
    ReadOnly,
    /// An event moves only between calendars of one account.
    OtherAccount,
    /// The series can't be split at that instance: nothing of it is left from there, or its rule
    /// can't be read.
    CantSplit,
    /// Whether an event repeats is a change to its whole series, never to one instance.
    RepeatsWholeSeries,
    /// The calendar isn't a guest of the event: there is no invitation to answer.
    NotInvited,
    /// It would change nothing.
    Unchanged,
    /// The calendar is one of the account's own, which stay in its list.
    OwnCalendar,
}

impl fmt::Display for IntentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotFound => "It’s no longer in the calendar.",
            Self::ReadOnly => "That calendar can only be read.",
            Self::OtherAccount => "Events move only between the calendars of one account.",
            Self::CantSplit => "Nothing of the series is left from this event on.",
            Self::RepeatsWholeSeries => "Whether an event repeats is changed for its whole series.",
            Self::NotInvited => "That calendar isn’t invited to the event.",
            Self::Unchanged => "That would change nothing.",
            Self::OwnCalendar => "An account’s own calendars stay in its list.",
        })
    }
}

impl std::error::Error for IntentError {}

/// Why a change couldn't be taken back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UndoError {
    /// Its service has it, and nothing puts it back as it was.
    AlreadySaved,
    /// A calendar it changed isn't here any more: its account was removed.
    NotFound,
}

impl fmt::Display for UndoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::AlreadySaved => "That change has already been saved.",
            Self::NotFound => "It’s no longer in the calendar.",
        })
    }
}

impl std::error::Error for UndoError {}

/// A new event of the person's own on `calendar` at `time`, with nothing else said about it yet:
/// they organize it, and it is reminded of as the calendar reminds. `random` draws its id.
pub fn new_event(calendar: &Calendar, time: EventTime, random: &mut impl FnMut() -> u128) -> Event {
    let me = owner(calendar);
    Event { organizer: Some(me.clone()), creator: Some(me), ..Event::new(calendar.id, new_event_id(random()), time) }
}

/// The person whose calendar `calendar` is, as an event of theirs names them. A primary calendar's
/// id is its owner's address; another calendar's names no one.
pub fn owner(calendar: &Calendar) -> Person {
    Person { email: calendar.primary.then(|| calendar.remote.clone()), name: None, is_self: true }
}

/// A new event like `event` on `calendar` at `time`: what it says and who comes, the guests invited
/// anew (their answers to `event` don't carry over), with a new call of its own when `event` had
/// one and its calendar can make one. How a series carried on from an instance starts, and how an
/// event is duplicated. `random` draws the ids it needs.
pub fn copy_of(event: &Event, calendar: &Calendar, time: EventTime, random: &mut impl FnMut() -> u128) -> Event {
    let attendees = event
        .attendees
        .iter()
        .map(|attendee| match attendee.is_self {
            true => attendee.clone(),
            false => Attendee { response: Response::NeedsAction, comment: None, ..attendee.clone() },
        })
        .collect();
    let conference = (event.conference.is_some() && calendar.can_add_google_meet())
        .then(|| Conference::new_google_meet(new_event_id(random())));
    Event {
        title: event.title.clone(),
        details: event.details.clone(),
        location: event.location.clone(),
        color: event.color.clone(),
        availability: event.availability,
        visibility: event.visibility,
        reminders: event.reminders.clone(),
        guest_permissions: event.guest_permissions,
        organizer: event.organizer.clone(),
        creator: event.creator.clone(),
        attendees,
        conference,
        ..Event::new(calendar.id, new_event_id(random()), time)
    }
}

/// `changes`, made to one occurrence of `series` (at `occurrence`), as a change to the series: its
/// time moved as the occurrence's was, and a rule that takes its day from the series' first day
/// (weekly on one weekday, monthly on a date or a weekday's place) following it to its new day,
/// unless the change says itself how the series repeats. `zone` is the one the series counts in.
pub fn series_changes(series: &Event, occurrence: &EventTime, changes: EventChanges, zone: &TimeZone) -> EventChanges {
    let Some(moved) = &changes.time else { return changes };
    let time = series.time.moved_by(occurrence, moved, zone);
    let recurrence = match (&changes.recurrence, &series.series) {
        (None, Series::Recurring(recurrence)) => {
            let following = recurrence.moving_first_day(first_day(&series.time, zone), first_day(&time, zone));
            (following != *recurrence).then_some(RecurrenceChange::Repeats(following))
        }
        (chosen, _) => chosen.clone(),
    };
    EventChanges { time: Some(time), recurrence, ..changes }
}

/// The series `series` carried on from its instance at `at` by `recurrence`, the lines that carry
/// it on: a new series on the same calendar whose first instance is where `series` put that
/// instance.
pub fn following_series(
    series: &Event,
    at: InstanceStart,
    recurrence: Recurrence,
    calendar: &Calendar,
    zone: &TimeZone,
    random: &mut impl FnMut() -> u128,
) -> Event {
    let time = series.time.moved_to(at, zone);
    Event { series: Series::Recurring(recurrence), ..copy_of(series, calendar, time, random) }
}

/// The day `time` starts on: its own zone's, else `zone`'s.
fn first_day(time: &EventTime, zone: &TimeZone) -> Date {
    match time {
        EventTime::AllDay { start, .. } => *start,
        EventTime::Timed { start, .. } => start.to_zoned(time.zone().unwrap_or_else(|| zone.clone())).date(),
    }
}

#[cfg(test)]
mod tests;
