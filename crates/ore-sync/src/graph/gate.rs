//! How many of an account's requests Outlook is asked at once. It runs four of an app's on a mailbox
//! at a time and turns more away, and its people ask that one turned away wait as long as it says
//! before it goes again (<https://learn.microsoft.com/en-us/graph/throttling>). So every request the
//! account makes, from whichever of its workers, goes through one [`Gate`], which has a place for
//! each Outlook runs at once, and shuts while Outlook asks to be left alone.
//!
//! Requests go in their turns: the person's first ([`Priority`]), then in the order they were asked.
//! A batch holds many, which Outlook runs side by side: it takes every place that is free as its turn
//! comes, and doesn't wait for more, as one long answer (a large message) may keep a place for
//! minutes. Should what is under way then come to more than Outlook runs, it turns some of the batch
//! away, and those go again.
//!
//! The gate shuts for as long as Outlook says, or longer each time in a row ([`Standing`]). What
//! waits out a short hold goes after it; a long one, longer than anyone waits, is for the account's
//! syncing to wait out ([`ServerError::RateLimited`]).

use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use ore_core::ServerError;

use crate::Timer;
use crate::quota::Priority;
use crate::standing::{LONGEST_HOLD, Standing};

/// How many of an app's requests Outlook runs on one mailbox at once.
pub(super) const PLACES: usize = 4;

/// The longest a request waits for the gate to open again, before the account's syncing is told to.
const LONGEST_WAIT: Duration = LONGEST_HOLD.saturating_add(Duration::from_secs(1));

/// Which of an account's requests are under way, which wait, and whether Outlook holds them back.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Turns {
    /// How many places are free.
    free: usize,
    /// The requests waiting to go.
    waiting: Vec<Ask>,
    /// How many requests have asked to go, ever.
    asked: u64,
    standing: Standing,
}

/// A request asking to go. In order of their turns.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Ask {
    priority: Priority,
    /// Which of all the account's it is, counting up.
    number: u64,
    /// How many places it takes, or as many of them as are free.
    places: usize,
}

/// What happened at an account's gate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Event {
    /// This request is to go, for the first time or having waited as it was told to.
    Asking(Ask),
    /// A request that took this many places has its answer, or never will.
    Left(usize),
    /// Outlook turned down a request that went at `sent`, for asking too much, and asked to be left
    /// alone this long, where it said.
    Throttled { sent: Duration, asked: Option<Duration> },
    /// Outlook took a request that went at `sent`.
    Taken { sent: Duration },
}

/// What the one asking is to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Effect {
    /// Send the request now, in these many places.
    Go(usize),
    /// Wait this long, then ask again.
    Wait(Duration),
    /// Ask again once another request leaves, or goes.
    Queue,
    /// Don't: Outlook asked to be left alone for longer than a request waits.
    GiveUp,
    /// Nothing more.
    Done,
}

/// `event`, at `now`, and what comes of it.
fn step(turns: &mut Turns, event: Event, now: Duration) -> Effect {
    match event {
        Event::Asking(ask) => {
            turns.waiting.retain(|waiting| waiting.number != ask.number);
            let effect = match turns.standing.holds(now) {
                Some(left) if left > LONGEST_WAIT => return Effect::GiveUp,
                Some(left) => Effect::Wait(left),
                None if turns.free == 0 || turns.waiting.iter().any(|before| *before < ask) => Effect::Queue,
                None => {
                    let places = ask.places.min(turns.free);
                    turns.free -= places;
                    return Effect::Go(places);
                }
            };
            turns.waiting.push(ask);
            effect
        }
        Event::Left(places) => {
            turns.free += places;
            Effect::Done
        }
        Event::Throttled { sent, asked } => {
            turns.standing = turns.standing.throttled(sent, asked, now);
            Effect::Done
        }
        Event::Taken { sent } => {
            turns.standing = turns.standing.taken(sent);
            Effect::Done
        }
    }
}

impl Turns {
    fn new() -> Self {
        Self { free: PLACES, waiting: Vec::new(), asked: 0, standing: Standing::Clear }
    }

    /// A request of `priority` that takes `places`, to go in its turn ([`Event::Asking`]).
    fn ask(&mut self, places: usize, priority: Priority) -> Ask {
        self.asked += 1;
        Ask { priority, number: self.asked, places: places.clamp(1, PLACES) }
    }
}

/// The gate all of an account's requests to Outlook go through, and the timer it keeps time by.
/// Every clone is the same gate.
#[derive(Clone)]
pub(super) struct Gate {
    turns: Arc<Mutex<Turns>>,
    /// Told as a request leaves or goes, for those that wait their turn.
    moved: Arc<Condvar>,
    timer: Arc<dyn Timer>,
}

/// A request's places at the gate, from when it went until it has its answer: given back as this is
/// dropped.
pub(super) struct Place<'g> {
    gate: &'g Gate,
    places: usize,
    sent: Sent,
}

/// When a request went: what the gate is told of Outlook's answer to it by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Sent(Duration);

impl Gate {
    pub fn new(timer: Arc<dyn Timer>) -> Self {
        Self { turns: Arc::new(Mutex::new(Turns::new())), moved: Arc::default(), timer }
    }

    /// Waits until a request of `priority` that takes `places` may go, and takes them. Rate limited
    /// when Outlook asked to be left alone for longer than a request waits.
    pub fn enter(&self, places: usize, priority: Priority) -> Result<Place<'_>, ServerError> {
        let mut turns = self.turns();
        let ask = turns.ask(places, priority);
        loop {
            // Read once the gate is this thread's, so that what went is dated in the order it did.
            let now = self.timer.elapsed();
            let effect = step(&mut turns, Event::Asking(ask), now);
            match effect {
                Effect::Go(places) => {
                    // The next in turn may find a place free too.
                    self.moved.notify_all();
                    return Ok(Place { gate: self, places, sent: Sent(now) });
                }
                Effect::Queue => turns = self.moved.wait(turns).unwrap_or_else(PoisonError::into_inner),
                Effect::Wait(how_long) => {
                    drop(turns);
                    self.timer.wait(how_long);
                    turns = self.turns();
                }
                Effect::GiveUp | Effect::Done => {
                    self.moved.notify_all();
                    return Err(ServerError::RateLimited("Outlook asked Ore to slow down for a while.".to_owned()));
                }
            }
        }
    }

    /// Outlook turned down the request that went at `sent` for asking too much, and `asked` to be
    /// left alone, where it said for how long: every request of the account waits a while.
    pub fn throttled(&self, sent: Sent, asked: Option<Duration>) {
        self.tell(Event::Throttled { sent: sent.0, asked });
    }

    /// Outlook took the request that went at `sent`.
    pub fn taken(&self, sent: Sent) {
        self.tell(Event::Taken { sent: sent.0 });
    }

    /// Waits `how_long` on the thread that asks, in no one's way.
    pub fn wait(&self, how_long: Duration) {
        self.timer.wait(how_long);
    }

    fn tell(&self, event: Event) {
        let mut turns = self.turns();
        let now = self.timer.elapsed();
        step(&mut turns, event, now);
        self.moved.notify_all();
    }

    fn turns(&self) -> MutexGuard<'_, Turns> {
        self.turns.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Place<'_> {
    /// When its request went.
    pub fn sent(&self) -> Sent {
        self.sent
    }
}

impl Drop for Place<'_> {
    fn drop(&mut self) {
        self.gate.tell(Event::Left(self.places));
    }
}

#[cfg(test)]
mod tests;
