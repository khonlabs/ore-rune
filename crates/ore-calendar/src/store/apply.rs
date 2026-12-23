//! The person's changes, carried out: each intent becomes the requests that make it, queued so
//! that it shows at once and its services are asked once its hold is over; and a change taken
//! back is dropped before its services hear of it, or, after, undone by the requests that reverse
//! it.

use std::sync::Arc;

use jiff::Timestamp;

use super::CalendarStore;
use crate::calendar::{Calendar, CalendarId};
use crate::change::EventChanges;
use crate::event::{Event, EventId, Response, Series};
use crate::intent::{self, CalendarIntent, Change, IntentError, Notice, Scope, Step, UndoError};
use crate::occurrence::Occurrence;
use crate::recurrence::Recurrence;
use crate::request::{HOLD, Work};
use crate::time::InstanceStart;

/// What a change to an occurrence reaches.
enum Reach {
    /// One row: a single event, or an instance (made a row of its own if its series made it).
    One { target: EventId, original: Box<Event> },
    /// The whole series.
    Series(Arc<Event>),
    /// The series from its instance at `at` on.
    Following { series: Arc<Event>, at: InstanceStart },
}

/// A request to queue: its work, whether guests are told, and what takes it back once sent.
type Planned = (Work, bool, Option<Work>);

impl CalendarStore {
    /// Carries out `intent` at `now`; what it takes to tell of it and take it back. `random`
    /// draws ids for what it makes (a series carried on from an instance, its call).
    pub fn apply(
        &mut self,
        intent: CalendarIntent,
        now: Timestamp,
        mut random: impl FnMut() -> u128,
    ) -> Result<Change, IntentError> {
        let (notice, planned) = match intent {
            CalendarIntent::Create { event, notify } => {
                self.writable(event.calendar)?;
                let reversal = Work::Delete { target: event.id() };
                (Some(Notice::Added), vec![(Work::Create(*event), notify, Some(reversal))])
            }
            CalendarIntent::Update { occurrence, scope, changes, notify } => {
                self.update(&occurrence, scope, changes, notify, &mut random)?
            }
            CalendarIntent::Delete { occurrence, scope, notify } => self.delete(&occurrence, scope, notify)?,
            CalendarIntent::Move { occurrence, to, changes, notify } => {
                self.move_event(&occurrence, to, changes, notify)?
            }
            CalendarIntent::Respond { target, response, comment } => {
                self.invitation(&target, response, comment.as_deref())?;
                (None, vec![(Work::Respond { target, response, comment }, false, None)])
            }
            CalendarIntent::ChangeCalendar { calendar, change } => {
                let shown = self.calendars.get(&calendar).ok_or(IntentError::NotFound)?;
                if change.applied_to(shown) == *shown {
                    return Err(IntentError::Unchanged);
                }
                (None, vec![(Work::ChangeCalendar { calendar, change }, false, None)])
            }
            CalendarIntent::RemoveCalendar { calendar } => {
                let shown = self.calendars.get(&calendar).ok_or(IntentError::NotFound)?;
                if !shown.is_removable() {
                    return Err(IntentError::OwnCalendar);
                }
                // Taken back only while its service hasn't heard of it.
                (Some(Notice::CalendarRemoved), vec![(Work::Unsubscribe { calendar }, false, None)])
            }
        };
        let calendar = planned.first().map(|(work, ..)| work.calendar());
        let account = calendar.and_then(|calendar| self.calendars.get(&calendar)).ok_or(IntentError::NotFound)?.account;
        let steps = planned
            .into_iter()
            .map(|(work, notify, reversal)| {
                // Guests told by email of a change aren't told of it taken back: it isn't.
                let reversal = reversal.filter(|_| !notify);
                Step { request: self.queue(work, notify, now + HOLD), reversal }
            })
            .collect();
        Ok(Change { notice, account, steps })
    }

    /// Takes `change` back at `now`: drops its requests when their services haven't heard of
    /// them, else queues what reverses each one sent, latest first. Nothing is taken back of a
    /// change to a calendar that has gone, with its account or from its list, nor of a move from
    /// one: the event would go back to a calendar no longer here.
    pub fn undo(&mut self, change: &Change, now: Timestamp) -> Result<(), UndoError> {
        let requests: Vec<_> = change.requests().collect();
        if self.cancel(&requests) {
            return Ok(());
        }
        let reversals: Option<Vec<(_, Work)>> =
            change.steps.iter().map(|step| Some((step.request, step.reversal.clone()?))).collect();
        let reversals = reversals.ok_or(UndoError::AlreadySaved)?;
        let gone = |calendar: CalendarId| !self.calendars.contains_key(&calendar);
        if reversals.iter().flat_map(|(_, reversal)| reversal.calendars()).any(gone) {
            return Err(UndoError::NotFound);
        }
        for (request, reversal) in reversals.into_iter().rev() {
            if !self.cancel(&[request]) {
                self.queue(reversal, false, now);
            }
        }
        Ok(())
    }

    fn update(
        &self,
        occurrence: &EventId,
        scope: Scope,
        changes: EventChanges,
        notify: bool,
        random: &mut impl FnMut() -> u128,
    ) -> Result<(Option<Notice>, Vec<Planned>), IntentError> {
        if changes.is_empty() {
            return Err(IntentError::Unchanged);
        }
        let notice = if changes.only_moves() { Notice::Moved } else { Notice::Changed };
        let (shown, reach) = self.reach(occurrence, scope)?;
        let planned = match reach {
            Reach::One { target, original } => {
                if target.instance.is_some() && changes.recurrence.is_some() {
                    return Err(IntentError::RepeatsWholeSeries);
                }
                let reversal =
                    changes.reverting(&original).map(|back| Work::Update { target: target.clone(), changes: back });
                (Some(notice), vec![(Work::Update { target, changes }, notify, reversal)])
            }
            Reach::Series(series) => {
                let changes = intent::series_changes(&series, &shown.time, changes, &self.series_zone(&series));
                if changes.is_empty() {
                    return Err(IntentError::Unchanged);
                }
                let reversal =
                    changes.reverting(&series).map(|back| Work::Update { target: series.id(), changes: back });
                (Some(notice), vec![(Work::Update { target: series.id(), changes }, notify, reversal)])
            }
            Reach::Following { series, at } => {
                let zone = self.series_zone(&series);
                let calendar = self.calendars.get(&series.calendar).ok_or(IntentError::NotFound)?;
                let (_, rest) = self.split(&series, at)?;
                let rest = rest.ok_or(IntentError::CantSplit)?;
                let following = intent::following_series(&series, at, rest, calendar, &zone, random);
                let changes = intent::series_changes(&following, &shown.time, changes, &zone);
                if changes.is_empty() {
                    return Err(IntentError::Unchanged);
                }
                let following = Some(changes.applied_to(&following));
                let split = Work::Split { series: series.id(), at, following };
                (Some(Notice::EventsChanged), vec![(split, notify, None)])
            }
        };
        Ok(planned)
    }

    fn delete(
        &self,
        occurrence: &EventId,
        scope: Scope,
        notify: bool,
    ) -> Result<(Option<Notice>, Vec<Planned>), IntentError> {
        let (_, reach) = self.reach(occurrence, scope)?;
        Ok(match reach {
            Reach::One { target, original } => {
                // Only a single event of the person's own comes back whole: a series' instances
                // changed on their own, and an invitation's answers, would not.
                let restorable =
                    target.instance.is_none() && original.series == Series::Single && original.is_organizer();
                let reversal = restorable.then_some(Work::Restore(*original));
                (Some(Notice::Deleted), vec![(Work::Delete { target }, notify, reversal)])
            }
            Reach::Series(series) => {
                (Some(Notice::Deleted), vec![(Work::Delete { target: series.id() }, notify, None)])
            }
            Reach::Following { series, at } => {
                self.split(&series, at)?;
                let split = Work::Split { series: series.id(), at, following: None };
                (Some(Notice::EventsDeleted), vec![(split, notify, None)])
            }
        })
    }

    fn move_event(
        &self,
        occurrence: &EventId,
        to: CalendarId,
        changes: EventChanges,
        notify: bool,
    ) -> Result<(Option<Notice>, Vec<Planned>), IntentError> {
        let shown = self.occurrence(occurrence).ok_or(IntentError::NotFound)?;
        let whole = occurrence.whole();
        let event = self.event(&whole).cloned().ok_or(IntentError::NotFound)?;
        if event.calendar == to {
            return Err(IntentError::Unchanged);
        }
        let from = self.writable(event.calendar)?.account;
        if self.writable(to)?.account != from {
            return Err(IntentError::OtherAccount);
        }
        let moved = EventId { calendar: to, ..whole.clone() };
        let back = Work::Move { event: moved.clone(), to: event.calendar };
        let mut planned = vec![(Work::Move { event: whole, to }, notify, Some(back))];
        let changes = intent::series_changes(&event, &shown.time, changes, &self.series_zone(&event));
        if !changes.is_empty() {
            let reversal = changes.reverting(&event).map(|back| Work::Update { target: moved.clone(), changes: back });
            planned.push((Work::Update { target: moved, changes }, notify, reversal));
        }
        Ok((Some(Notice::MovedTo(to)), planned))
    }

    /// Checks there is an invitation under `target` to answer so, on a calendar the person may
    /// change: an answer goes through a calendar of their own, as its service takes no other.
    fn invitation(&self, target: &EventId, response: Response, comment: Option<&str>) -> Result<(), IntentError> {
        let row = match target.instance {
            None => self.event(target).map(|row| (**row).clone()),
            Some(_) => self.occurrence(target).map(|shown| self.as_row(&shown)),
        };
        let row = row.ok_or(IntentError::NotFound)?;
        self.writable(row.calendar)?;
        let me = row.self_attendee().filter(|_| !row.is_organizer()).ok_or(IntentError::NotInvited)?;
        if me.response == response && me.comment.as_deref() == comment {
            return Err(IntentError::Unchanged);
        }
        Ok(())
    }

    /// What a change to `occurrence` with `scope` reaches, with the occurrence as shown.
    fn reach(&self, occurrence: &EventId, scope: Scope) -> Result<(Occurrence, Reach), IntentError> {
        let shown = self.occurrence(occurrence).ok_or(IntentError::NotFound)?;
        self.writable(shown.event.calendar)?;
        let series = self.event(&occurrence.whole()).filter(|row| matches!(row.series, Series::Recurring(_))).cloned();
        let reach = match (occurrence.instance, series, scope) {
            (Some(at), Some(series), Scope::ThisAndFollowing) if at != series.time.instance_start() => {
                Reach::Following { series, at }
            }
            (Some(_), Some(series), Scope::ThisAndFollowing | Scope::AllEvents) => Reach::Series(series),
            _ => Reach::One { target: occurrence.clone(), original: Box::new(self.as_row(&shown)) },
        };
        Ok((shown, reach))
    }

    /// The occurrence as a row of its own: an instance its series makes, as the row it would get.
    fn as_row(&self, shown: &Occurrence) -> Event {
        match (&shown.event.series, shown.instance) {
            (Series::Recurring(_), Some(start)) => shown.event.instance_row(start, &self.series_zone(&shown.event)),
            _ => (*shown.event).clone(),
        }
    }

    /// `series` split at its instance at `at`: the lines that end it before, and those that carry it
    /// on from there, when any would ([`Recurrence::split`]).
    fn split(&self, series: &Event, at: InstanceStart) -> Result<(Recurrence, Option<Recurrence>), IntentError> {
        let Series::Recurring(recurrence) = &series.series else { return Err(IntentError::CantSplit) };
        let split = recurrence.split(at, series.time.instance_start(), &self.series_zone(series));
        split.ok_or(IntentError::CantSplit)
    }

    /// Calendar `id`, when the person can change its events.
    fn writable(&self, id: CalendarId) -> Result<&Calendar, IntentError> {
        let calendar = self.calendars.get(&id).ok_or(IntentError::NotFound)?;
        if calendar.is_writable() { Ok(calendar) } else { Err(IntentError::ReadOnly) }
    }
}

#[cfg(test)]
mod tests;
