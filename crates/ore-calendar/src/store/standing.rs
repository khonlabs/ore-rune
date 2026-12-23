//! How the changes on their way stand on each other. One made after another to the same event waits
//! for it, and where one comes to nothing, so may the other: an event deleted before its service
//! heard of it is never made, one refused is asked for again as it has been changed since, an edit
//! refused makes way for the next, and what was said of an event where it couldn't go is said of it
//! where it stayed.

use std::collections::BTreeSet;

use jiff::Timestamp;

use super::CalendarStore;
use crate::calendar::CalendarId;
use crate::event::EventId;
use crate::request::{Effect, Request, RequestId, Signal, Work, step};

/// An event made here and deleted again, none of which its service is to hear of.
pub(super) struct Unmade {
    /// Every change to it, in the order they were made.
    pub requests: Vec<RequestId>,
    /// When its deletion can't be taken back any more.
    pub at: Timestamp,
}

/// What comes of a change its service refused.
pub(super) enum Standing {
    /// It stays, still shown, for the person to try again or let go.
    Kept,
    /// It goes, and what the service has shows again.
    LetGo,
    /// It goes, and nothing shows otherwise for it: the changes after it leave nothing of it to see.
    Overtaken,
}

impl CalendarStore {
    /// What comes of the event `request` is to make, when it was deleted again before its service had
    /// it: none while it is to be made, or went on as a series of its own.
    pub(super) fn unmade(&self, request: &Request) -> Option<Unmade> {
        let Work::Create(event) = &request.work else { return None };
        if !request.is_droppable() {
            return None;
        }
        // Every calendar it was on, one after the other.
        let mut places = BTreeSet::from([event.id()]);
        let mut requests = vec![request.id];
        for later in self.after(request.id) {
            if !later.work.events().any(|whole| places.contains(&whole)) {
                continue;
            }
            requests.push(later.id);
            match &later.work {
                Work::Move { to, .. } => {
                    places.insert(EventId { calendar: *to, ..event.id() });
                }
                Work::Split { following: Some(_), .. } => return None,
                Work::Delete { target } if target.instance.is_none() => {
                    return later.stage.due().map(|at| Unmade { requests, at });
                }
                _ => {}
            }
        }
        None
    }

    /// The work of request `id` as its service is asked for it at `now`: the event it makes with the
    /// changes made to it since whose time has come too. They go on their own as well, as the event may
    /// have been made without them; but refused as it was, it may be taken as it is now. A change to
    /// when a series happens, made after one to an instance of its own, waits: that instance is one of
    /// the series as it was.
    pub(super) fn brought_up_to_date(&mut self, id: RequestId, now: Timestamp) -> Option<Work> {
        let mut work = self.requests.get(&id)?.work.clone();
        let (Work::Create(event) | Work::Split { following: Some(event), .. }) = &mut work else { return Some(work) };
        let whole = event.id();
        let mut has_changed_instance = false;
        for (&later, request) in self.requests.range_mut(RequestId(id.0 + 1)..) {
            if !request.work.events().any(|changed| changed == whole) {
                continue;
            }
            let is_due = request.stage.due().is_some_and(|due| due <= now);
            let Work::Update { target, changes } = &request.work else { break };
            let says_when = changes.time.is_some() || changes.recurrence.is_some();
            if !is_due || (has_changed_instance && says_when) {
                break;
            }
            if *target != whole {
                has_changed_instance = true;
                continue;
            }
            *event = changes.applied_to(event);
            // Its service hears of it with this.
            request.reached = true;
            self.journal.requests.insert(later);
        }
        Some(work)
    }

    /// Asks again, from `due` on, for the changes refused before that share an event with `work`, a
    /// change just made to it: refused once more, they make way for it. But for making the event it
    /// deletes, which is best left at that ([`unmade`](Self::unmade)).
    pub(super) fn try_again_with(&mut self, work: &Work, due: Timestamp) {
        let changed: BTreeSet<EventId> = work.events().collect();
        let deletes = matches!(work, Work::Delete { target } if target.instance.is_none());
        for request in self.requests.values_mut() {
            let shares_an_event = request.work.events().any(|whole| changed.contains(&whole));
            let makes_it = deletes && matches!(request.work, Work::Create(_));
            if shares_an_event && !makes_it && step(&mut request.stage, Signal::Retry(due)) != Effect::None {
                self.journal.requests.insert(request.id);
            }
        }
    }

    /// What comes of `request`, refused. A new event stays, as does what a series split goes on as
    /// once it was changed itself: no one else has them. An edit stays while it is the last change to
    /// its event; the changes made since would wait for it without end, so it makes way for them.
    pub(super) fn standing_after(&self, request: &Request) -> Standing {
        let made = match &request.work {
            Work::Create(event) | Work::Split { following: Some(event), .. } => Some(event.id()),
            Work::Update { .. } | Work::Split { following: None, .. } => None,
            _ => return Standing::LetGo,
        };
        let families = self.changed_together(request.work.events());
        let without = self.requests.values().filter(|other| other.id != request.id);
        if self.shown_with(&families, self.requests.values()) == self.shown_with(&families, without) {
            return Standing::Overtaken;
        }
        let keys = request.work.keys();
        let waiting: Vec<EventId> = self
            .after(request.id)
            .filter(|later| later.work.keys().iter().any(|key| keys.contains(key)))
            .flat_map(|later| later.work.events())
            .collect();
        let is_new = matches!(request.work, Work::Create(_));
        match waiting.is_empty() || is_new || made.is_some_and(|made| waiting.contains(&made)) {
            true => Standing::Kept,
            false => Standing::LetGo,
        }
    }

    /// Makes the changes that came after request `id`, a move of `event` to `to` its service won't
    /// make, to the event where it stays. One that takes it back there has nothing left to do.
    pub(super) fn turn_back(&mut self, id: RequestId, event: &EventId, to: CalendarId) {
        let stays = event.calendar;
        // What isn't there after all: the event, and any series split off it there.
        let mut elsewhere = BTreeSet::from([EventId { calendar: to, ..event.whole() }]);
        let mut changed = BTreeSet::from([event.whole()]);
        let mut nothing_left = Vec::new();
        for (&later, request) in self.requests.range_mut(RequestId(id.0 + 1)..) {
            let Some(subject) = request.work.events().next().filter(|subject| elsewhere.contains(subject)) else {
                continue;
            };
            match &request.work {
                Work::Move { to, .. } => {
                    elsewhere.remove(&subject);
                    if *to == stays {
                        nothing_left.push(later);
                    }
                }
                Work::Split { following: Some(following), .. } => {
                    elsewhere.insert(following.id());
                }
                _ => {}
            }
            changed.extend(request.work.events());
            request.work.make_on(stays);
            changed.extend(request.work.events());
            self.journal.requests.insert(later);
        }
        for later in nothing_left {
            self.requests.remove(&later);
        }
        self.rebuild(changed);
    }

    /// Of the requests `ids`, those that can be dropped as if they were never made: their services
    /// haven't heard of them, or refused them, and no other change made after them waits on one
    /// (dropping it would take the later one's ground with it).
    pub(super) fn droppable(&self, ids: impl IntoIterator<Item = RequestId>) -> BTreeSet<RequestId> {
        let latest_first: BTreeSet<RequestId> = ids.into_iter().collect();
        let mut droppable = BTreeSet::new();
        for id in latest_first.into_iter().rev() {
            let Some(request) = self.requests.get(&id).filter(|request| request.is_droppable()) else { continue };
            let keys = request.work.keys();
            let waits = |later: &Request| later.work.keys().iter().any(|key| keys.contains(key));
            if !self.after(id).any(|later| !droppable.contains(&later.id) && waits(later)) {
                droppable.insert(id);
            }
        }
        droppable
    }

    /// The requests made after `id`, in the order they were made.
    fn after(&self, id: RequestId) -> impl Iterator<Item = &Request> {
        self.requests.range(RequestId(id.0 + 1)..).map(|(_, request)| request)
    }
}

#[cfg(test)]
mod tests;
