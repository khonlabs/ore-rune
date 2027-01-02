//! Changes the person asks for, in their terms: an event added, edited, deleted or moved to another
//! calendar, an invitation answered, a calendar shown otherwise or taken off its account's list.
//! The store turns each into requests to the calendars' services
//! ([`CalendarStore::apply`](crate::CalendarStore::apply)); an edit to a repeating event reaches the
//! instances the person chose: this one, this one and those after it, or all of them.

use std::fmt;

use jiff::Span;
use jiff::tz::TimeZone;
use ore_core::AccountId;

use crate::calendar::{Calendar, CalendarId};
use crate::change::{CalendarListChange, EventChanges, RecurrenceChange};
use crate::event::{Attendee, Conference, Event, EventId, Person, Response, Series, new_event_id};
use crate::recurrence::{Recurrence, SeriesMove};
use crate::request::{RequestId, Work};
use crate::rule::Frequency;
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
        /// When it happened as the person changed it, where that may not be when it does now: a change
        /// to its time moves its series as far as from there.
        seen: Option<EventTime>,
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
        /// As for an update.
        seen: Option<EventTime>,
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
    /// The id the occurrence it was made to had, and the one it has since, when it hasn't that one
    /// any more: an occurrence goes by where its series puts it, so it has another once the series
    /// moves, and none once a repeat chosen for the series leaves it out, while another occurrence
    /// may have the one it had. Taken back, it goes by the first again.
    pub renamed: Option<(EventId, Option<EventId>)>,
    pub(crate) steps: Vec<Step>,
}

/// A request a change queued, and what takes it back once its service has it: none when nothing
/// would put things back as they were, or when guests were told of it by email.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Step {
    pub request: RequestId,
    /// In the order they go; empty when an earlier request's reversal takes this one back too.
    pub reversal: Option<Vec<Work>>,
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
    /// It stays where it is: someone else organizes it, or it is of a kind no calendar moves.
    StaysOnCalendar,
    /// The series can't be split at that instance: nothing of it is left from there, or no lines
    /// say the same instances as a series of their own, as where its rule can't be read.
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
            Self::StaysOnCalendar => "That event can’t go to another calendar.",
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
    /// A calendar it changed isn't here any more: it was taken off its account's list, or its
    /// account was removed.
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
    Person { email: calendar.primary.then(|| calendar.remote.as_str().into()), name: None, is_self: true }
}

/// A new event like `event` on `calendar` at `time`: what it says, its files and who comes, the
/// guests invited anew (their answers to `event` don't carry over), with a new call of its own when
/// `event` had one and its calendar can make one. How a series carried on from an instance starts,
/// and how an event is duplicated. `random` draws the ids it needs.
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
        .then(|| Box::new(Conference::new_google_meet(new_event_id(random()))));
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
        attachments: event.attachments.clone(),
        ..Event::new(calendar.id, new_event_id(random()), time)
    }
}

/// `changes`, made to one occurrence of `series` (at `occurrence`), as a change to the series: it
/// moves whole as the occurrence did ([`SeriesMove`]), its time and its recurrence, or, when the
/// change says itself how the series repeats, the dates that leaves out and adds. A series made to
/// happen once happens when the occurrence does: that is the event the person had before them. `zone`
/// is the one the series counts in.
pub fn series_changes(series: &Event, occurrence: &EventTime, changes: EventChanges, zone: &TimeZone) -> EventChanges {
    let edited = changes.time.as_ref().unwrap_or(occurrence);
    if changes.recurrence == Some(RecurrenceChange::Once) {
        return EventChanges { time: Some(edited.clone()), ..changes };
    }
    let Series::Recurring(before) = &series.series else { return changes };
    let by = changes.time.as_ref().map(|moved| SeriesMove::new(&series.time, before, occurrence, moved, zone));
    let first = by.as_ref().map_or(&series.time, SeriesMove::time);
    let (time, recurrence) = match &changes.recurrence {
        Some(RecurrenceChange::Repeats(chosen)) => {
            let recurrence = by.as_ref().map_or_else(|| chosen.clone(), |by| by.moving_dates(chosen));
            (starting_in_step(first, &recurrence, edited, zone), recurrence)
        }
        _ => (first.clone(), by.as_ref().map_or_else(|| before.clone(), SeriesMove::recurrence)),
    };
    let time = Some(time).filter(|time| *time != series.time);
    let recurrence = (recurrence != *before).then_some(RecurrenceChange::Repeats(recurrence));
    EventChanges { time, recurrence, ..changes }
}

/// When a series at `time` starts so that `chosen`, a repeat picked for its occurrence at `edited`,
/// puts an event there: every other week from the first Monday passes the second one by, the one the
/// person said it of. As it is when it does already, or nothing makes it.
fn starting_in_step(time: &EventTime, chosen: &Recurrence, edited: &EventTime, zone: &TimeZone) -> EventTime {
    let zone = &time.zone().unwrap_or_else(|| zone.clone());
    let puts_one_there = |time: &EventTime| {
        let series = Series::Recurring(chosen.clone());
        Event { series, ..Event::new(CalendarId::default(), "", time.clone()) }.makes(edited.instance_start(), zone)
    };
    let parsed = chosen.parsed(time.is_all_day(), zone);
    let Some(rule) = parsed.editable_rule().filter(|_| !puts_one_there(time)) else { return time.clone() };
    let interval = i64::from(rule.interval);
    let round = match rule.frequency {
        Frequency::Daily => Span::new().try_days(interval),
        Frequency::Weekly => Span::new().try_weeks(interval),
        Frequency::Monthly => Span::new().try_months(interval),
        Frequency::Yearly => Span::new().try_years(interval),
    };
    let (first, last) = (time.first_day(zone), edited.first_day(zone));
    // Each day of one round of the rule: from the next round on, it only starts later in step.
    let past = round.ok().and_then(|round| first.checked_add(round).ok()).unwrap_or(first);
    let days = first.series(Span::new().days(1)).take_while(|day| *day < past && *day <= last);
    let later = days
        .filter(|day| rule.picked_dates(*day).next() == Some(*day))
        .map(|day| time.moved_to(InstanceStart::Day(day), zone))
        .find(puts_one_there);
    later.unwrap_or_else(|| time.clone())
}

/// The series `series` carried on from its instance at `at` by `recurrence`, the lines that carry
/// it on: a new series on the same calendar, of the same kind and as sure to happen, whose first
/// instance is where `series` put that instance.
pub fn following_series(
    series: &Event,
    at: InstanceStart,
    recurrence: Recurrence,
    calendar: &Calendar,
    zone: &TimeZone,
    random: &mut impl FnMut() -> u128,
) -> Event {
    let time = series.time.moved_to(at, zone);
    Event {
        series: Series::Recurring(recurrence),
        status: series.status,
        kind: series.kind.clone(),
        ..copy_of(series, calendar, time, random)
    }
}

#[cfg(test)]
mod tests;
