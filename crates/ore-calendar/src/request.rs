//! Changes made here on their way to each calendar's service. A change shows at once; its service
//! is asked a moment later ([`HOLD`]), so a change taken back at once never reaches it. Changes to
//! one event go to its service one at a time, in the order they were made: a change waits for every
//! earlier one that shares a [`Key`] with it.
//!
//! When each request is asked is one state machine, [`step`]: the store keeps each request with
//! its [`Stage`]. Whoever talks to the service takes what is due and answers each with an
//! [`Outcome`].

use jiff::{SignedDuration, Timestamp};
use ore_core::retry::wait_after;

use crate::calendar::{Calendar, CalendarId};
use crate::change::{CalendarListChange, EventChanges};
use crate::event::{Event, EventId, Response};
use crate::time::InstanceStart;

/// How long a change made here waits before its service is asked: long enough to take it back
/// with Undo before anyone else sees it.
pub const HOLD: SignedDuration = SignedDuration::from_secs(5);

/// How many times a service may have trouble with a request (busy, or answering what can't be
/// read) before the request is given up: trouble that keeps coming is a refusal.
pub const MOST_TROUBLES: u32 = 8;

/// A request's id, in the order requests were made.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RequestId(pub u64);

/// A change on its way to a calendar's service, and where asking for it stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub id: RequestId,
    pub work: Work,
    /// The guests are told by email.
    pub notify: bool,
    pub stage: Stage,
    /// It has been asked: the service may have done it though its answer never came, so asking
    /// again looks first for what the first try did. Trying again after a refusal keeps it so.
    pub reached: bool,
}

impl Request {
    /// A request for `work`, to be asked from `due` on: [`HOLD`] after it was made, or at once for
    /// one that takes back a change its service already has.
    pub fn new(id: RequestId, work: Work, notify: bool, due: Timestamp) -> Self {
        Self { id, work, notify, stage: Stage::first(due), reached: false }
    }

    /// Whether its service was never asked for it: it waits for its hold alone, or for a change ahead
    /// of it.
    pub(crate) fn is_held(&self) -> bool {
        matches!(self.stage, Stage::Due { tries, .. } if tries.asked == 0)
    }

    /// Whether dropping it takes back all it did: its service never heard of it, or refused it.
    pub(crate) fn is_droppable(&self) -> bool {
        match self.stage {
            Stage::Due { .. } => !self.reached,
            Stage::Asked { .. } => false,
            Stage::Failed { .. } => true,
        }
    }
}

/// What a request asks of a calendar's service.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Work {
    /// Make this event, under the id given here.
    Create(Event),
    /// Change the event or instance so.
    Update { target: EventId, changes: EventChanges },
    /// Delete the event or instance, or the whole series.
    Delete { target: EventId },
    /// Answer an invitation to the event or instance, or to the whole series.
    Respond { target: EventId, response: Response, comment: Option<String> },
    /// Move the event or the whole series to another calendar of the same account.
    Move { event: EventId, to: CalendarId },
    /// End the series before its instance at `at`, and start `following` there in its place;
    /// nothing in its place when the instances from `at` on are deleted.
    Split { series: EventId, at: InstanceStart, following: Option<Event> },
    /// Put back an event deleted here whose deletion its service has had.
    Restore(Event),
    /// Change how a calendar shows in its account's list.
    ChangeCalendar { calendar: CalendarId, change: CalendarListChange },
    /// Take a calendar off its account's list: it and its events go from every device.
    Unsubscribe { calendar: CalendarId },
}

/// What requests wait on each other by: one event (a single event, or a series with its
/// instances), or a calendar's place in its account's list.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Key {
    Event(EventId),
    Calendar(CalendarId),
}

impl Work {
    /// The calendar whose service is asked: for a move, the one the event leaves.
    pub fn calendar(&self) -> CalendarId {
        match self {
            Self::Create(event) | Self::Restore(event) => event.calendar,
            Self::Update { target, .. } | Self::Delete { target } | Self::Respond { target, .. } => target.calendar,
            Self::Move { event, .. } => event.calendar,
            Self::Split { series, .. } => series.calendar,
            Self::ChangeCalendar { calendar, .. } | Self::Unsubscribe { calendar } => *calendar,
        }
    }

    /// Every calendar it reaches: the one whose service is asked and, for a move, the one the
    /// event goes to.
    pub fn calendars(&self) -> impl Iterator<Item = CalendarId> {
        let to = match self {
            Self::Move { to, .. } => Some(*to),
            _ => None,
        };
        std::iter::once(self.calendar()).chain(to)
    }

    /// What it waits on, and what waits on it.
    pub fn keys(&self) -> Vec<Key> {
        match self {
            Self::Create(event) | Self::Restore(event) => vec![Key::Event(event.id().whole())],
            Self::Update { target, .. } | Self::Delete { target } | Self::Respond { target, .. } => {
                vec![Key::Event(target.whole())]
            }
            Self::Move { event, to } => {
                let event = event.whole();
                let moved = EventId { calendar: *to, ..event.clone() };
                vec![Key::Event(event), Key::Event(moved)]
            }
            Self::Split { series, following, .. } => {
                let mut keys = vec![Key::Event(series.whole())];
                keys.extend(following.iter().map(|following| Key::Event(following.id().whole())));
                keys
            }
            Self::ChangeCalendar { calendar, .. } | Self::Unsubscribe { calendar } => vec![Key::Calendar(*calendar)],
        }
    }

    /// Has it made to the event as it is on `calendar`, a series it splits off with it.
    pub(crate) fn make_on(&mut self, calendar: CalendarId) {
        match self {
            Self::Create(event) | Self::Restore(event) => event.calendar = calendar,
            Self::Update { target, .. } | Self::Delete { target } | Self::Respond { target, .. } => {
                target.calendar = calendar;
            }
            Self::Move { event, .. } => event.calendar = calendar,
            Self::Split { series, following, .. } => {
                series.calendar = calendar;
                if let Some(following) = following {
                    following.calendar = calendar;
                }
            }
            Self::ChangeCalendar { .. } | Self::Unsubscribe { .. } => {}
        }
    }

    /// The events it changes, each as a whole: the one it is about first.
    pub fn events(&self) -> impl Iterator<Item = EventId> {
        self.keys().into_iter().filter_map(|key| match key {
            Key::Event(event) => Some(event),
            Key::Calendar(_) => None,
        })
    }

    /// Whether it changes occurrence `id`: that one alone, or with the whole it is of.
    pub(crate) fn changes_occurrence(&self, id: &EventId) -> bool {
        match self {
            Self::Update { target, .. } if target.instance.is_some() => target == id,
            _ => self.events().any(|changed| changed == id.whole()),
        }
    }
}

/// Where asking for a request stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stage {
    /// To be asked from `at` on.
    Due { at: Timestamp, tries: Tries },
    /// Asked at `since`; the answer not yet come.
    Asked { since: Timestamp, tries: Tries },
    /// Refused. Kept, the change still shown, until the person tries again or lets it go, or Ore opens
    /// again.
    Failed { reason: String },
}

/// How often a request has been asked, and how often its service had trouble with it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tries {
    pub asked: u32,
    pub troubles: u32,
}

impl Stage {
    /// Not asked yet, and to be from `at` on.
    pub fn first(at: Timestamp) -> Self {
        Self::Due { at, tries: Tries::default() }
    }

    /// When it is next asked; none while an answer is awaited, or after a refusal.
    pub fn due(&self) -> Option<Timestamp> {
        match self {
            Self::Due { at, .. } => Some(*at),
            Self::Asked { .. } | Self::Failed { .. } => None,
        }
    }

    /// The stage one saved in this one is in when Ore opens again: a try on its way when Ore
    /// closed is asked again at once, since its answer will never come, and so is one refused, which
    /// may have been as Ore closed, no one hearing of it.
    pub fn reopened(self) -> Self {
        match self {
            Self::Asked { since, tries } => Self::Due { at: since, tries },
            Self::Failed { .. } => Self::first(Timestamp::MIN),
            Self::Due { .. } => self,
        }
    }
}

/// What happens to a request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Signal {
    /// Whoever talks to the service came for what is due at this time.
    Tick(Timestamp),
    /// The service couldn't be reached at this time (no connection, signed out, asked to slow
    /// down), which says nothing of the request: it is asked again, later each time.
    Unreachable(Timestamp),
    /// The service had trouble with it at `now`: busy, or answering what couldn't be read. Asked
    /// again, later each time, unless the trouble has come too often.
    Trouble { now: Timestamp, reason: String },
    /// The service won't do it.
    Refused(String),
    /// The person asks for a refused request to be tried again, at this time.
    Retry(Timestamp),
    /// The way to the service is open again at this time: what waits is asked at once.
    Hurry(Timestamp),
}

/// What a step asks of whoever keeps the request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Nothing: the signal means nothing in the stage it came in.
    None,
    /// Its stage changed; keep it as it now is.
    Changed,
    /// Ask the service.
    Ask,
    /// It failed: given up, or kept for the person to try again.
    Failed,
}

/// Moves a request in `stage` on by `signal`.
pub fn step(stage: &mut Stage, signal: Signal) -> Effect {
    let next = match (&*stage, signal) {
        (Stage::Due { at, tries }, Signal::Tick(now)) if *at <= now => {
            Stage::Asked { since: now, tries: Tries { asked: tries.asked + 1, ..*tries } }
        }
        (Stage::Asked { tries, .. }, Signal::Unreachable(now)) => {
            Stage::Due { at: now + wait_after(tries.asked), tries: *tries }
        }
        (Stage::Asked { tries, .. }, Signal::Trouble { now, reason }) => {
            let tries = Tries { troubles: tries.troubles + 1, ..*tries };
            if tries.troubles >= MOST_TROUBLES {
                Stage::Failed { reason }
            } else {
                Stage::Due { at: now + wait_after(tries.asked), tries }
            }
        }
        (Stage::Asked { .. }, Signal::Refused(reason)) => Stage::Failed { reason },
        (Stage::Failed { .. }, Signal::Retry(now)) => Stage::first(now),
        (Stage::Due { at, tries }, Signal::Hurry(now)) if *at > now => Stage::Due { at: now, tries: *tries },
        _ => return Effect::None,
    };
    let effect = match next {
        Stage::Asked { .. } => Effect::Ask,
        Stage::Failed { .. } => Effect::Failed,
        Stage::Due { .. } => Effect::Changed,
    };
    *stage = next;
    effect
}

/// How a calendar's service answered a request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// It did it.
    Done(Answer),
    /// The event isn't there any more: someone deleted it elsewhere.
    Gone,
    /// It couldn't be reached: asked again, later each time.
    Unreachable,
    /// It had trouble: asked again, later each time, until the trouble comes too often.
    Trouble(String),
    /// It won't, ever.
    Refused(String),
}

/// What a service gave back for a request it carried out: its copies of what the request changed,
/// which take the place of the ones here.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Answer {
    pub events: Vec<Event>,
    /// Rows it deleted: an event moved off a calendar, instances a split deleted.
    pub removed: Vec<EventId>,
    /// Its copy of the calendar, for a change to how a calendar shows.
    pub calendar: Option<Box<Calendar>>,
}

/// A change that didn't go through, for the person to be told.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Setback {
    /// The event was deleted elsewhere: the change is let go.
    DeletedElsewhere { request: RequestId },
    /// The service refused to save the change. It stays shown, kept until the person tries it
    /// again or lets it go.
    NotSaved { request: RequestId, reason: String },
    /// The account can't have the kind of event, by [`Kind::name`](crate::event::Kind::name): it
    /// isn't offered again. Kept like [`Setback::NotSaved`].
    UnsupportedKind { request: RequestId, kind: String, reason: String },
    /// The service refused the change, which is let go: what the service has shows again.
    Refused { request: RequestId, work: Box<Work>, reason: String },
}

impl Setback {
    /// The request let go of, with nothing of it left to take back; none while it is kept.
    pub fn let_go(&self) -> Option<RequestId> {
        match self {
            Self::DeletedElsewhere { request } | Self::Refused { request, .. } => Some(*request),
            Self::NotSaved { .. } | Self::UnsupportedKind { .. } => None,
        }
    }
}

#[cfg(test)]
mod tests;
