//! Where an invitation in mail stands on the person's calendars: their copy of its event, which an
//! answer goes to, when that happens now, and what else of theirs happens at the same time. Mail
//! stays as it was sent, so an older invitation than the last one says a time the event has moved
//! from; the calendar's is the time an answer is for.
//!
//! The person's copy is the one on one of their own calendars, each account's primary one, where
//! invitations land: a copy on someone else's calendar they only see answers for that someone, if
//! for anyone. The account the invitation came to is looked at first.

use std::sync::Arc;

use jiff::tz::TimeZone;
use ore_core::AccountId;

use super::Invitation;
use crate::busy::takes_time;
use crate::event::{Event, EventId, Response, Series};
use crate::occurrence::Occurrence;
use crate::permissions::Permissions;
use crate::store::CalendarStore;
use crate::time::{EventTime, InstanceStart, instant};

/// An invitation as the person's calendars see it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Standing {
    pub event: OnCalendar,
    /// When it happens on their calendar, where that is another time than the invitation says:
    /// moved since, a time a guest proposes, or an update the calendar hasn't had yet.
    pub moved: Option<EventTime>,
    /// Their other timed events that take its time (their calendar's, once it is there), in the
    /// order a day shows them: what they'd have to miss to come. None for an all-day event or one
    /// called off.
    pub clashes: Vec<Occurrence>,
}

/// Whether the invitation's event is on one of the person's calendars, and what they may do there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OnCalendar {
    /// On none of them: not yet, most likely, for an invitation that has just come.
    Missing,
    /// On one where they may answer it: their answer so far (`NeedsAction` before any), and the
    /// event an answer goes to: the whole series, for an invitation to one.
    Answerable { answer: Response, target: EventId },
    /// On one where there's nothing for them to answer: theirs to organize, a copy they aren't a
    /// guest on, or a calendar they may only read.
    Held(EventId),
}

impl Invitation {
    /// Where it stands on the calendars in `store`, for whoever got it through `account`; all-day
    /// days and clashes read in `display`, the person's zone.
    pub fn standing(&self, store: &CalendarStore, account: AccountId, display: &TimeZone) -> Standing {
        let copy = self.copy(store, account);
        let time = copy.as_ref().map_or(&self.time, |copy| &copy.time);
        Standing {
            event: self.on_calendar(store, copy.as_ref()),
            moved: (!self.cancelled && !self.is_at(time, display)).then(|| time.clone()),
            clashes: self.clashes(store, time, display),
        }
    }

    /// Whether `time` is when it says its event happens. One that says no end says nothing of it.
    fn is_at(&self, time: &EventTime, display: &TimeZone) -> bool {
        let [ours, theirs] = [&self.time, time].map(|time| time.window(display));
        self.time.is_all_day() == time.is_all_day()
            && ours.start == theirs.start
            && (ours.end == theirs.end || ours.end == ours.start)
    }

    fn on_calendar(&self, store: &CalendarStore, copy: Option<&Occurrence>) -> OnCalendar {
        let Some(copy) = copy else { return OnCalendar::Missing };
        let id = copy.id();
        let target = if self.is_series() { id.whole() } else { id };
        let may_answer =
            store.calendar(copy.event.calendar).is_some_and(|calendar| Permissions::of(&copy.event, calendar).respond);
        match copy.event.my_response().filter(|_| may_answer) {
            Some(answer) => OnCalendar::Answerable { answer, target },
            None => OnCalendar::Held(target),
        }
    }

    /// The person's copy of its event, at the instance it's about: on `account`'s primary calendar
    /// before another account's, and among those one they are a guest on before one they aren't.
    /// A copy organized by someone else than the invitation says is another event under the same
    /// UID, which mail from anyone can name: an answer from the invitation must not reach it.
    fn copy(&self, store: &CalendarStore, account: AccountId) -> Option<Occurrence> {
        let mut copies: Vec<Arc<Event>> = store
            .copies(&self.uid)
            .into_iter()
            .filter(|copy| store.calendar(copy.calendar).is_some_and(|calendar| calendar.primary))
            .filter(|copy| self.organizes(copy))
            .collect();
        let rank = |copy: &Arc<Event>| {
            let elsewhere = store.calendar(copy.calendar).is_none_or(|calendar| calendar.account != account);
            (elsewhere, copy.self_attendee().is_none())
        };
        copies.sort_by_key(rank);
        copies.iter().find_map(|copy| self.at_instance(store, copy))
    }

    /// Whether the invitation's organizer organizes `copy`: one of the person's own, which names
    /// none, or one whose organizer has the address the invitation's has.
    fn organizes(&self, copy: &Event) -> bool {
        let Some(theirs) = copy.organizer.as_ref().and_then(|organizer| organizer.email.as_deref()) else {
            return true;
        };
        let ours = self.organizer.as_ref().and_then(|organizer| organizer.email.as_deref());
        ours.is_some_and(|ours| ore_core::same_email(ours, theirs))
    }

    /// The occurrence of `copy` the invitation is about: an instance of a series, or the single
    /// event or series whole. None when `copy` doesn't hold it, as an instance's own row doesn't
    /// hold its series.
    fn at_instance(&self, store: &CalendarStore, copy: &Event) -> Option<Occurrence> {
        let whole = copy.id().whole();
        match (self.instance, &copy.series) {
            // Invited to one instance alone, which the calendar keeps as an event of its own.
            (Some(_), Series::Single) | (None, Series::Single | Series::Recurring(_)) => store.occurrence(&whole),
            (Some(start), _) => {
                let instance = |start| store.occurrence(&EventId { instance: Some(start), ..whole.clone() });
                instance(start).or_else(|| instance(self.as_counted_in(&store.occurrence(&whole)?.time, start)?))
            }
            (None, Series::Instance { .. }) => None,
        }
    }

    /// The instance `start` names in a series first at `first` when it names it in the other way
    /// than the series counts: the one that day, for a series at a time of day, or on the day it
    /// starts, for one of whole days. None when it names it in the series' own way.
    fn as_counted_in(&self, first: &EventTime, start: InstanceStart) -> Option<InstanceStart> {
        match (start, first) {
            (InstanceStart::Day(day), EventTime::Timed { start: first, .. }) => {
                let local = day.to_datetime(self.zone.to_datetime(*first).time());
                Some(InstanceStart::At(instant(local, &self.zone)))
            }
            (InstanceStart::At(at), EventTime::AllDay { .. }) => {
                Some(InstanceStart::Day(self.zone.to_datetime(at).date()))
            }
            _ => None,
        }
    }

    /// The person's own events that take `time`, when it happens, besides its own copies.
    fn clashes(&self, store: &CalendarStore, time: &EventTime, display: &TimeZone) -> Vec<Occurrence> {
        if self.cancelled || time.is_all_day() {
            return Vec::new();
        }
        let window = time.window(display);
        store
            .own_occurrences(window, display)
            .into_iter()
            .filter(|other| !other.time.is_all_day() && takes_time(&other.event))
            .filter(|other| other.event.uid.as_deref() != Some(self.uid.as_str()))
            .filter(|other| {
                let theirs = other.time.window(display);
                theirs.start < window.end && theirs.end > window.start
            })
            .collect()
    }
}

#[cfg(test)]
mod tests;
