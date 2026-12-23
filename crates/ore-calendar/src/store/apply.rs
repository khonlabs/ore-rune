//! The person's changes, carried out: each intent becomes the requests that make it, queued so
//! that it shows at once and its services are asked once its hold is over; and a change taken
//! back is dropped before its services hear of it, or, after, undone by the requests that reverse
//! it.

use std::collections::BTreeSet;
use std::sync::Arc;

use jiff::Timestamp;

use super::families::Families;
use super::series::{self, Edited};
use super::{CalendarStore, overlay};
use crate::calendar::{Calendar, CalendarId};
use crate::change::EventChanges;
use crate::event::{Event, EventId, Response, Series};
use crate::intent::{self, CalendarIntent, Change, IntentError, Notice, Scope, Step, UndoError};
use crate::occurrence::Occurrence;
use crate::permissions::Permissions;
use crate::recurrence::Recurrence;
use crate::request::{HOLD, Request, RequestId, Work};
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
type Planned = (Work, bool, Option<Vec<Work>>);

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
                let reversal = vec![Work::Delete { target: event.id() }];
                (Some(Notice::Added), vec![(Work::Create(self.counting(*event)), notify, Some(reversal))])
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

    /// Takes `change` back at `now`: drops each request its service hasn't heard of, or refused, and
    /// queues what reverses each one sent, latest first; all of it, or none when nothing reverses one
    /// that was sent. Nothing is taken back of a change to a calendar that has gone, with its account
    /// or from its list, nor of a move from one: the event would go back to a calendar no longer here.
    /// Nor is it of a change to an event deleted since; of one to a series, what it did to instances
    /// deleted since is left be.
    pub fn undo(&mut self, change: &Change, now: Timestamp) -> Result<(), UndoError> {
        let (unsent, reversals) = self.undoing(change)?;
        unsent.into_iter().rev().for_each(|id| self.drop_request(id));
        for work in reversals {
            self.queue(work, false, now);
        }
        Ok(())
    }

    /// Whether [`undo`](Self::undo) takes `change` back as things stand.
    pub fn can_undo(&self, change: &Change) -> bool {
        self.undoing(change).is_ok()
    }

    /// What taking `change` back drops, and what it queues in turn.
    fn undoing(&self, change: &Change) -> Result<(BTreeSet<RequestId>, Vec<Work>), UndoError> {
        let unsent = self.droppable(change.requests());
        let sent = change.steps.iter().rev().filter(|step| !unsent.contains(&step.request));
        let reversals: Option<Vec<Vec<Work>>> = sent.map(|step| step.reversal.clone()).collect();
        let mut reversals = reversals.ok_or(UndoError::AlreadySaved)?.concat();
        if reversals.is_empty() {
            return Ok((unsent, reversals));
        }
        if reversals.iter().flat_map(Work::calendars).any(|calendar| !self.calendars.contains_key(&calendar)) {
            return Err(UndoError::NotFound);
        }
        let families = self.changed_together(reversals.iter().flat_map(Work::events));
        let left = self.requests.values().filter(|request| !unsent.contains(&request.id));
        let mut rows = self.shown_with(&families, left);
        let zone_of = |event: &Event| self.series_zone(event);
        reversals.retain(|work| {
            let is_here = overlay::finds(work, &rows, &zone_of);
            overlay::apply(work, &mut rows, &zone_of);
            is_here
        });
        if reversals.is_empty() { Err(UndoError::NotFound) } else { Ok((unsent, reversals)) }
    }

    /// Whether nothing takes `change` back any more, whatever the person does next: one of its
    /// requests is with its service, and nothing reverses it, or not on a calendar still here.
    pub fn is_past_undo(&self, change: &Change) -> bool {
        let gone = |calendar: CalendarId| !self.calendars.contains_key(&calendar);
        change.steps.iter().any(|step| {
            let droppable = self.requests.get(&step.request).is_some_and(Request::is_droppable);
            let reversal = step.reversal.as_ref();
            !droppable && reversal.is_none_or(|works| works.iter().flat_map(Work::calendars).any(gone))
        })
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
                (Some(notice), vec![self.change_one(target, &original, changes, notify)])
            }
            Reach::Series(series) => {
                let family = self.shown_family(&series.id());
                (Some(notice), self.change_series(&family, &series, &shown, &changes, notify)?)
            }
            Reach::Following { series, at } => {
                (Some(Notice::EventsChanged), self.split_series(&series, at, &shown, &changes, notify, random)?)
            }
        };
        Ok(planned)
    }

    /// The request that makes `changes` to the one row `target`, now `original`.
    fn change_one(&self, target: EventId, original: &Event, changes: EventChanges, notify: bool) -> Planned {
        let changes = self.counting_after(changes, original);
        let reversal = changes.reverting(original);
        let reversal = reversal.map(|back| vec![Work::Update { target: target.clone(), changes: back }]);
        (Work::Update { target, changes }, notify, reversal)
    }

    /// `event` as its calendar can have it, in the zone it counts in ([`Event::counting_in`]).
    fn counting(&self, event: Event) -> Event {
        let zone = self.series_zone(&event);
        event.counting_in(&zone)
    }

    /// `changes` to `event`, saying the zone it then counts its instances in when they have it repeat,
    /// or change when it does.
    fn counting_after(&self, changes: EventChanges, event: &Event) -> EventChanges {
        if changes.recurrence.is_none() && changes.time.is_none() {
            return changes;
        }
        let changed = changes.applied_to(event);
        let counting = self.counting(changed.clone());
        if counting.time == changed.time { changes } else { EventChanges { time: Some(counting.time), ..changes } }
    }

    /// The requests that make `changes`, made to the occurrence `shown`, to all the events of
    /// `series`, whose rows are `family`. Its guests are told of the series' own change; what was
    /// changed on its own is only put back as it was. All of it is taken back with the first.
    fn change_series(
        &self,
        family: &Families,
        series: &Event,
        shown: &Occurrence,
        changes: &EventChanges,
        notify: bool,
    ) -> Result<Vec<Planned>, IntentError> {
        let zone_of = |event: &Event| self.series_zone(event);
        let whole = series.id();
        let edited = Edited { instance: shown.instance, time: &shown.time };
        let wanted = series::wanted(family, series, &edited, changes, &zone_of);
        let steps = series::steps(&whole, family, &wanted, &zone_of);
        if steps.is_empty() {
            return Err(IntentError::Unchanged);
        }
        let mut done = family.clone();
        for step in &steps {
            overlay::apply(step, &mut done, &zone_of);
        }
        let mut reversal = (!changes.is_for_good(series)).then(|| series::steps(&whole, &done, family, &zone_of));
        let planned = steps.into_iter().enumerate().map(|(place, step)| {
            let rest = reversal.as_ref().map(|_| Vec::new());
            (step, notify && place == 0, std::mem::replace(&mut reversal, rest))
        });
        Ok(planned.collect())
    }

    /// The requests that end `series` before its instance at `at` and carry it on as a new one, all of
    /// whose events have `changes`, made to the occurrence `shown`.
    fn split_series(
        &self,
        series: &Event,
        at: InstanceStart,
        shown: &Occurrence,
        changes: &EventChanges,
        notify: bool,
        random: &mut impl FnMut() -> u128,
    ) -> Result<Vec<Planned>, IntentError> {
        let zone_of = |event: &Event| self.series_zone(event);
        let zone = zone_of(series);
        let calendar = self.calendars.get(&series.calendar).ok_or(IntentError::NotFound)?;
        let (_, rest) = self.split(series, at)?;
        let rest = rest.ok_or(IntentError::CantSplit)?;
        let carried = intent::following_series(series, at, rest, calendar, &zone, random);
        let family = series::carried_on(&self.shown_family(&series.id()), series, at, &carried, &zone);
        let edited = Edited { instance: Some(at), time: &shown.time };
        let mut wanted = series::wanted(&family, &carried, &edited, changes, &zone_of);
        if wanted == family {
            return Err(IntentError::Unchanged);
        }
        let whole = carried.id();
        let following = wanted.get(&whole).map_or(carried, |following| (**following).clone());
        // A series made new has nothing deleted from it yet: it leaves those out from its start.
        let following = Arc::new(series::leaving_out_deleted(&following, &wanted, |_| true, &zone_of));
        wanted.insert(following.clone());
        let mut made = Families::default();
        made.insert(following.clone());
        let own = series::steps(&whole, &made, &wanted, &zone_of);
        let split = Work::Split { series: series.id(), at, following: Some((*following).clone()) };
        Ok(std::iter::once((split, notify, None)).chain(own.into_iter().map(|step| (step, false, None))).collect())
    }

    /// The rows shown of the family `whole`.
    fn shown_family(&self, whole: &EventId) -> Families {
        let mut family = Families::default();
        for row in self.rows.family(whole) {
            family.insert(row.clone());
        }
        family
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
                let reversal = restorable.then(|| vec![Work::Restore(*original)]);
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
        let calendar = self.writable(event.calendar)?;
        let from = calendar.account;
        if self.writable(to)?.account != from {
            return Err(IntentError::OtherAccount);
        }
        if !Permissions::of(&event, calendar).move_to_another_calendar {
            return Err(IntentError::StaysOnCalendar);
        }
        let moved = EventId { calendar: to, ..whole.clone() };
        let back = Work::Move { event: moved.clone(), to: event.calendar };
        let going = Work::Move { event: whole.clone(), to };
        let mut family = self.shown_family(&whole);
        overlay::apply(&going, &mut family, &|event| self.series_zone(event));
        let mut planned = vec![(going, notify, Some(vec![back]))];
        match family.get(&moved) {
            Some(series) if matches!(series.series, Series::Recurring(_)) => {
                match self.change_series(&family, series, &shown, &changes, notify) {
                    Ok(changed) => planned.extend(changed),
                    Err(IntentError::Unchanged) => {}
                    Err(error) => return Err(error),
                }
            }
            _ if !changes.is_empty() => {
                planned.push(self.change_one(moved, &event, changes, notify));
            }
            _ => {}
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
