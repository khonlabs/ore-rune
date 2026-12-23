//! The changes on their way to each calendar's service. A change made here is queued and shows at
//! once; its service is asked once its hold is over and every earlier change that shares a
//! [`Key`] with it has been answered, so the changes to one event reach its service one at a time,
//! in the order they were made. An answer lets the change go: done, the service's copies take the
//! change in; refused, it is either kept for the person to try again, as their next change to the
//! event does by itself, or let go, the service's copy showing again.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Arc;

use jiff::Timestamp;
use ore_core::AccountId;

use super::families::Families;
use super::standing::Standing;
use super::{CalendarStore, overlay};
use crate::calendar::{Calendar, CalendarId};
use crate::event::{Event, EventId, Kind, Status};
use crate::request::{Answer, Effect, Key, Outcome, Request, RequestId, Setback, Signal, Stage, Work, step};

/// A request handed out to be asked of its calendar's service, with what asking it takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    pub request: RequestId,
    pub account: AccountId,
    pub work: Work,
    /// The guests are told by email.
    pub notify: bool,
    /// An earlier try may have done it, its answer lost: look first for what it did.
    pub reached: bool,
    /// The service's ids for the calendars the work names.
    pub calendars: BTreeMap<CalendarId, String>,
    /// The rows the work changes as it asks the service to make them: the service's copies with
    /// this change made over them. A row deleted is here, cancelled.
    pub rows: Vec<Arc<Event>>,
}

impl CalendarStore {
    pub fn request(&self, id: RequestId) -> Option<&Request> {
        self.requests.get(&id)
    }

    /// The changes their services refused that are kept for the person to try again or let go.
    pub fn failed_requests(&self) -> impl Iterator<Item = &Request> {
        self.requests.values().filter(|request| matches!(request.stage, Stage::Failed { .. }))
    }

    /// The change to occurrence `id`, or to the whole it is of, that its service refused and that is
    /// kept for the person to try again or let go, and why it was refused.
    pub fn unsaved(&self, id: &EventId) -> Option<(RequestId, &str)> {
        self.requests.values().find_map(|request| match &request.stage {
            Stage::Failed { reason } if request.work.changes_occurrence(id) => Some((request.id, reason.as_str())),
            _ => None,
        })
    }

    /// Queues `work`, shown at once and asked from `due` on. A later answer to the same
    /// invitation, or a later change of the same setting of a calendar, takes the place of an
    /// earlier one its service hasn't been asked yet; and a change to the event refused before is
    /// tried again with it.
    pub(super) fn queue(&mut self, work: Work, notify: bool, due: Timestamp) -> RequestId {
        if let Some(replaced) = self.replaced_by(&work) {
            self.requests.remove(&replaced);
            self.journal.requests.insert(replaced);
        }
        self.try_again_with(&work, due);
        self.next_request += 1;
        let id = RequestId(self.next_request);
        let request = Request::new(id, work, notify, due);
        self.journal.requests.insert(id);
        let families: Vec<EventId> = request.work.events().collect();
        let calendar = calendar_changed(&request.work);
        self.requests.insert(id, request);
        self.rebuild(families);
        if let Some(calendar) = calendar {
            self.rebuild_calendar(calendar);
        }
        id
    }

    /// When `account`'s services next have something to be asked: none while nothing is, or all
    /// there is awaits an answer, a person, or a change ahead of it.
    pub fn requests_due(&self, account: AccountId) -> Option<Timestamp> {
        let due =
            |request: &Request| self.unmade(request).map_or_else(|| request.stage.due(), |unmade| Some(unmade.at));
        self.front_of_queue(account).filter_map(due).min()
    }

    /// Hands out what `account`'s services are to be asked at `now`: each change at the front of
    /// its queue whose time has come. Each is handed out once, until its call is answered
    /// ([`answer`](Self::answer)). An event deleted again before its service had it is never asked
    /// for.
    pub fn claim(&mut self, account: AccountId, now: Timestamp) -> Vec<Call> {
        let front: Vec<RequestId> = self.front_of_queue(account).map(|request| request.id).collect();
        let mut calls = Vec::new();
        for id in front {
            if let Some(unmade) = self.requests.get(&id).and_then(|request| self.unmade(request)) {
                if unmade.at <= now {
                    unmade.requests.into_iter().rev().for_each(|id| self.drop_request(id));
                }
                continue;
            }
            let Some(request) = self.requests.get_mut(&id) else { continue };
            if step(&mut request.stage, Signal::Tick(now)) != Effect::Ask {
                continue;
            }
            // The call says what came before it; from here on, it may reach the service too.
            let asked = request.clone();
            request.reached = true;
            self.journal.requests.insert(id);
            if let Some(work) = self.brought_up_to_date(id, now) {
                calls.push(self.call(account, Request { work, ..asked }));
            }
        }
        calls
    }

    /// Takes the service's answer to `call`, which [`claim`](Self::claim) handed out, at `now`;
    /// what the person is to be told when the change didn't go through. An answer to a change no
    /// longer asked (its calendar gone meanwhile) is let be.
    pub fn answer(&mut self, call: &Call, outcome: Outcome, now: Timestamp) -> Option<Setback> {
        let request = self.requests.get(&call.request).filter(|r| matches!(r.stage, Stage::Asked { .. }))?;
        let deletes = matches!(request.work, Work::Delete { .. } | Work::Unsubscribe { .. });
        let signal = match outcome {
            Outcome::Done(answer) => {
                self.done(call.request, Some(answer));
                return None;
            }
            // Deleting what is already gone, or taking a calendar off a list it is already off, has
            // done what it asked.
            Outcome::Gone if deletes => {
                self.done(call.request, None);
                return None;
            }
            Outcome::Gone => {
                self.deleted_elsewhere(call.request);
                return Some(Setback::DeletedElsewhere { request: call.request });
            }
            Outcome::Unreachable => Signal::Unreachable(now),
            Outcome::Trouble(reason) => Signal::Trouble { now, reason },
            Outcome::Refused(reason) => Signal::Refused(reason),
        };
        let request = self.requests.get_mut(&call.request)?;
        let effect = step(&mut request.stage, signal);
        self.journal.requests.insert(call.request);
        (effect == Effect::Failed).then(|| self.refused(call.request)).flatten()
    }

    /// Asks `account`'s services at once, at `now`, what waits for a later try: the way to them may be
    /// open again. A change still held goes once its hold is over, as the person may take it back.
    pub fn hurry(&mut self, account: AccountId, now: Timestamp) {
        let tried = self.requests_of(account).filter(|request| !request.is_held());
        let tried: Vec<RequestId> = tried.map(|request| request.id).collect();
        self.make_due(tried, now);
    }

    /// Ends the hold of every change made here at `now`: Ore is closing, with no one left to take one
    /// back. One its service was asked for already keeps its wait for a later try.
    pub fn end_hold(&mut self, now: Timestamp) {
        let held = self.requests.values().filter(|request| request.is_held());
        let held: Vec<RequestId> = held.map(|request| request.id).collect();
        self.make_due(held, now);
    }

    fn make_due(&mut self, requests: Vec<RequestId>, now: Timestamp) {
        for id in requests {
            let Some(request) = self.requests.get_mut(&id) else { continue };
            if step(&mut request.stage, Signal::Hurry(now)) != Effect::None {
                self.journal.requests.insert(id);
            }
        }
    }

    /// Whether `account`'s services have yet to answer for a change made here, asked already or to
    /// be by `now`.
    pub fn awaits_answer(&self, account: AccountId, now: Timestamp) -> bool {
        self.front_of_queue(account).any(|request| match request.stage {
            Stage::Asked { .. } => true,
            Stage::Due { at, .. } => at <= now,
            Stage::Failed { .. } => false,
        })
    }

    /// What `account`'s services were asked and haven't answered will never be answered: whoever
    /// asked them stopped, at `now`. Each is asked again later, as one that didn't reach its
    /// service, its call saying it may have.
    pub fn lose_answers(&mut self, account: AccountId, now: Timestamp) {
        let asked: Vec<RequestId> = self.requests_of(account).map(|request| request.id).collect();
        for id in asked {
            let Some(request) = self.requests.get_mut(&id) else { continue };
            if step(&mut request.stage, Signal::Unreachable(now)) != Effect::None {
                self.journal.requests.insert(id);
            }
        }
    }

    /// Asks again, from `now`, for a change its service refused; false when `id` names none.
    pub fn retry(&mut self, id: RequestId, now: Timestamp) -> bool {
        let Some(request) = self.requests.get_mut(&id) else { return false };
        let retried = step(&mut request.stage, Signal::Retry(now)) != Effect::None;
        if retried {
            self.journal.requests.insert(id);
            self.revision += 1;
        }
        retried
    }

    /// Lets go of a change its service refused: what the service has shows again. False when `id`
    /// names none.
    pub fn discard(&mut self, id: RequestId) -> bool {
        if !self.requests.get(&id).is_some_and(|request| matches!(request.stage, Stage::Failed { .. })) {
            return false;
        }
        self.drop_request(id);
        true
    }

    /// Takes back changes their services haven't heard of, or refused: all of them, or none when
    /// one may be with its service or a later change waits on one ([`droppable`](Self::droppable)).
    pub fn cancel(&mut self, ids: &[RequestId]) -> bool {
        let droppable = self.droppable(ids.iter().copied());
        let all = ids.iter().all(|id| droppable.contains(id));
        if all {
            droppable.into_iter().rev().for_each(|id| self.drop_request(id));
        }
        all
    }

    /// The requests made to `account`'s calendars, in the order they were made.
    fn requests_of(&self, account: AccountId) -> impl Iterator<Item = &Request> {
        self.requests.values().filter(move |request| {
            self.listed.get(&request.work.calendar()).is_some_and(|listed| listed.calendar.account == account)
        })
    }

    /// `account`'s requests that wait on no other: none made before them shares a key with them.
    fn front_of_queue(&self, account: AccountId) -> impl Iterator<Item = &Request> {
        let mut taken: HashSet<Key> = HashSet::new();
        let front: HashSet<RequestId> = self
            .requests
            .values()
            .filter(|request| {
                let keys = request.work.keys();
                let free = keys.iter().all(|key| !taken.contains(key));
                taken.extend(keys);
                free
            })
            .map(|request| request.id)
            .collect();
        self.requests_of(account).filter(move |request| front.contains(&request.id))
    }

    /// The earlier request `work` takes the place of: the last one sharing a key with it, when it
    /// is the same kind of change to the same thing and was never asked.
    fn replaced_by(&self, work: &Work) -> Option<RequestId> {
        let keys = work.keys();
        let latest =
            self.requests.values().rev().find(|request| request.work.keys().iter().any(|k| keys.contains(k)))?;
        let unasked = !latest.reached && matches!(latest.stage, Stage::Due { tries, .. } if tries.asked == 0);
        let replaces = match (&latest.work, work) {
            (Work::Respond { target: earlier, .. }, Work::Respond { target, .. }) => earlier == target,
            (
                Work::ChangeCalendar { calendar: earlier, change: earlier_change },
                Work::ChangeCalendar { calendar, change },
            ) => earlier == calendar && change.replaces(earlier_change),
            _ => false,
        };
        (unasked && replaces).then_some(latest.id)
    }

    fn call(&self, account: AccountId, mut request: Request) -> Call {
        let mut named: BTreeSet<CalendarId> = request.work.events().map(|whole| whole.calendar).collect();
        named.insert(request.work.calendar());
        let calendars =
            named.into_iter().filter_map(|id| Some((id, self.listed.get(&id)?.calendar.remote.clone()))).collect();
        let mut rows: Vec<Arc<Event>> = self.made_over_copies(&request.work).rows().cloned().collect();
        if let Work::Split { series, at, .. } = &mut request.work
            && let Some(master) = self.server.get(series)
        {
            *at = master.found_at(*at, &self.series_zone(master));
            // Those of its own the series ends before, for its service to be asked to delete.
            let ended = |row: &&Arc<Event>| row.series.instance_start().is_some_and(|start| start >= *at);
            let ended = self.server.family(series).filter(ended);
            rows.extend(ended.map(|row| Arc::new(Event { status: Status::Cancelled, ..(**row).clone() })));
        }
        Call {
            request: request.id,
            account,
            work: request.work,
            notify: request.notify,
            reached: request.reached,
            calendars,
            rows,
        }
    }

    /// The services' copies of the families `work` changes, with it made over them.
    fn made_over_copies(&self, work: &Work) -> Families {
        let mut copies = Families::default();
        for whole in work.events() {
            for row in self.server.family(&whole) {
                copies.insert(row.clone());
            }
        }
        overlay::apply(work, &mut copies, &|event| self.series_zone(event));
        copies
    }

    /// Request `id` was done: the services' copies take its work in, then whatever copies the
    /// service gave back, which are its own word. A calendar taken off its list goes with its
    /// events.
    fn done(&mut self, id: RequestId, answer: Option<Answer>) {
        let Some(request) = self.requests.remove(&id) else { return };
        self.journal.requests.insert(id);
        if let Work::Unsubscribe { calendar } = request.work {
            self.remove_calendar(calendar);
            return;
        }
        let mut changed: BTreeSet<EventId> = request.work.events().collect();
        self.take_in(&request.work, &mut changed);
        if answer.is_some() {
            self.note_kept(&request.work);
        }
        let answer = answer.unwrap_or_default();
        for event in answer.events {
            if self.listed.contains_key(&event.calendar) {
                self.take_copy(event, &mut changed);
            }
        }
        self.remove_copies(&answer.removed, &mut changed);
        if let Some(calendar) = calendar_changed(&request.work)
            && let Some(listed) = self.listed.get_mut(&calendar)
        {
            listed.calendar = match answer.calendar {
                Some(copy) => Calendar { id: calendar, account: listed.calendar.account, ..*copy },
                None => {
                    let mut copy = listed.calendar.clone();
                    overlay::apply_to_calendar(&request.work, &mut copy);
                    copy
                }
            };
            self.journal.calendars.insert(calendar);
            self.rebuild_calendar(calendar);
        }
        self.rebuild(changed);
    }

    /// The service says the event request `id` was about isn't there: its copy goes as deleted
    /// elsewhere, and the request with it.
    fn deleted_elsewhere(&mut self, id: RequestId) {
        let Some(request) = self.requests.remove(&id) else { return };
        self.journal.requests.insert(id);
        let mut changed: BTreeSet<EventId> = request.work.events().collect();
        let target = match &request.work {
            Work::Update { target, .. } | Work::Respond { target, .. } | Work::Delete { target } => Some(target),
            Work::Move { event, .. } => Some(event),
            Work::Split { series, .. } => Some(series),
            Work::Create(_) | Work::Restore(_) | Work::ChangeCalendar { .. } | Work::Unsubscribe { .. } => None,
        };
        if let Some(target) = target {
            self.take_in(&Work::Delete { target: target.clone() }, &mut changed);
        }
        self.rebuild(changed);
        if let Some(calendar) = calendar_changed(&request.work) {
            self.rebuild_calendar(calendar);
        }
    }

    /// Request `id`, its stage now failed, was refused for good. A new event, an edit or a split
    /// is kept, still shown, for the person to try again or let go, while it keeps no later change
    /// from its service ([`standing_after`](Self::standing_after)); anything else is let go.
    fn refused(&mut self, id: RequestId) -> Option<Setback> {
        let request = self.requests.get(&id)?;
        let Stage::Failed { reason } = &request.stage else { return None };
        let (work, reason) = (request.work.clone(), reason.clone());
        self.revision += 1;
        match (self.standing_after(request), work) {
            (Standing::Overtaken, _) => {
                self.drop_request(id);
                None
            }
            (Standing::Kept, Work::Create(event)) if event.kind != Kind::Standard => {
                let kind = event.kind.name().to_owned();
                if let Some(account) = self.listed.get(&event.calendar).map(|listed| listed.calendar.account) {
                    let unsupported = kind.clone();
                    self.change_account(account, |kept| {
                        kept.unsupported.insert(unsupported);
                    });
                }
                Some(Setback::UnsupportedKind { request: id, kind, reason })
            }
            (Standing::Kept, _) => Some(Setback::NotSaved { request: id, reason }),
            (Standing::LetGo, work) => {
                self.drop_request(id);
                if let Work::Move { event, to } = &work {
                    self.turn_back(id, event, *to);
                }
                Some(Setback::Refused { request: id, work: Box::new(work), reason })
            }
        }
    }

    /// Lets request `id` go unasked: what it changed shows as it would without it.
    pub(super) fn drop_request(&mut self, id: RequestId) {
        let Some(request) = self.requests.remove(&id) else { return };
        self.journal.requests.insert(id);
        self.rebuild(request.work.events().collect::<Vec<_>>());
        if let Some(calendar) = calendar_changed(&request.work) {
            self.rebuild_calendar(calendar);
        }
    }

    /// The services' copies take in `work`, done by their service, noting the families in
    /// `changed`. A single event or a series it cancels is gone, with its instances.
    fn take_in(&mut self, work: &Work, changed: &mut BTreeSet<EventId>) {
        let mut copies = self.made_over_copies(work);
        copies.drop_deleted();
        for whole in work.events() {
            for row in self.server.take_family(&whole) {
                self.journal.events.insert(row.id());
            }
        }
        for row in copies.rows() {
            let id = row.id();
            self.journal.events.insert(id.clone());
            changed.insert(id.whole());
            self.server.insert(row.clone());
        }
    }

    /// The rows `work` left are its service's now that it did it, so a reading of their calendar under
    /// way keeps them.
    fn note_kept(&mut self, work: &Work) {
        for whole in work.events() {
            let left: Vec<EventId> = self.server.family(&whole).map(|row| row.id()).collect();
            for id in left {
                self.note_listed(&id);
            }
        }
    }
}

/// The calendar whose place in its account's list `work` changes.
fn calendar_changed(work: &Work) -> Option<CalendarId> {
    match work {
        Work::ChangeCalendar { calendar, .. } | Work::Unsubscribe { calendar } => Some(*calendar),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
