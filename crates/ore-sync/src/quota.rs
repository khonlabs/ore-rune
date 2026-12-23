//! Keeping an account's requests to a web API within the quota the API gives one person's account:
//! so many units in any minute, counted over the minute just gone. Each request costs units by
//! what it asks, and a batch the sum of the requests in it. A request turned down still costs
//! what it would have.
//!
//! Every request an account makes of the API, from whichever of its workers, spends from one
//! [`Quota`]. A request the minute just gone has no room for waits until enough of that minute
//! has passed. Ore spends a little under the quota ([`Budget::under`]), because its clock and the
//! API's differ by the time a request takes to arrive.
//!
//! Whoever asks says whom it is for ([`Priority`]). What Ore reads for its own sake, weeks of mail to
//! list or a whole account to look over, takes every unit it is let: it goes only while a third of
//! the budget is left, so that a message the person opens meanwhile, or new mail, finds room at once.
//! Requests that wait have their turns: the person's first, then in the order they were asked. A
//! later one goes sooner only when there is room for all those before it too, so that a large batch
//! never waits behind small requests that keep fitting in where it doesn't.
//!
//! If the API turns a request down for asking too much all the same (the person's other copies of Ore
//! asked meanwhile), every request of the account is held back for a while, as the API asks: a
//! second at first, twice as long each time in a row ([`Standing::Held`]). The request turned down
//! is asked again after the hold, up to [`TRIES`] times in all.
//!
//! The quota keeps time by a [`Timer`] the app gives it, and waits on the worker that asks.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// Units of a quota.
pub(crate) type Units = u32;

/// How many times a request is asked in all while the API turns it down for asking too much. The
/// holds before the last try come to half a minute.
pub(crate) const TRIES: u32 = 6;

/// The longest one refusal holds an account's requests back: past the minute the API counts over.
const LONGEST_HOLD: Duration = Duration::from_secs(64);

/// How soon a request asks again when what it waits for is only that those before it go, each woken
/// on its own worker.
const BEAT: Duration = Duration::from_secs(1);

/// What measures time and waits it out: the app's, or a test's. It tells how long it has run and not
/// what the clock says: one set back, or forward, would have a quota wait for hours, or spend twice.
pub trait Timer: Send + Sync {
    /// How long it has run: never less than it said before.
    fn elapsed(&self) -> Duration;

    /// Waits `how_long` on the thread that asks.
    fn wait(&self, how_long: Duration);
}

/// Whom an account's request is for, the first to have its turn first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Priority {
    /// The person, who waits for it, or would notice it late: what they open, look for, send or
    /// change, and new mail.
    Person,
    /// Ore, reading on its own what is long to read, or looking over what it holds.
    Background,
}

/// What Ore lets an account spend of an API's quota in any `window`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Budget {
    pub units: Units,
    pub window: Duration,
}

impl Budget {
    /// Ore's budget under a quota of `quota` units a minute: nine tenths of it.
    pub const fn under(quota: Units) -> Self {
        Self { units: quota / 10 * 9, window: Duration::from_secs(60) }
    }

    /// How much of it may be spent once a request of `priority` goes: all of it for the person, two
    /// thirds in the background.
    fn limit(&self, priority: Priority) -> Units {
        match priority {
            Priority::Person => self.units,
            Priority::Background => self.units / 3 * 2,
        }
    }
}

/// What an account has spent of an API's quota within the budget's window, which of its requests
/// wait, and whether the API is holding it back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Allowance {
    budget: Budget,
    /// What went within the window, oldest first: when, and for how many units.
    spent: VecDeque<(Duration, Units)>,
    /// The requests waiting to go.
    waiting: Vec<Ask>,
    /// How many requests have asked to go, ever.
    asked: u64,
    standing: Standing,
}

/// A request asking to go. In order of their turns.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Ask {
    priority: Priority,
    /// Which of all the account's it is, counting up.
    number: u64,
    /// What it costs, or all its priority may ever spend when it costs more.
    units: Units,
}

/// Whether the API is holding an account's requests back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Standing {
    /// It takes whatever the budget lets go.
    Clear,
    /// It turned down a request that went at or after `since` for asking too much, the `strikes`th
    /// time in a row: nothing goes before `until`. A request sent since then that the API takes
    /// clears the hold.
    Held { since: Duration, until: Duration, strikes: u32 },
}

/// What happened to an account's allowance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Event {
    /// This request is to go, for the first time or having waited as it was told to.
    Asking(Ask),
    /// The API turned down a request that went at `sent`, for asking too much.
    Throttled { sent: Duration },
    /// The API took a request that went at `sent`: its answer was anything but that it asked too
    /// much.
    Taken { sent: Duration },
}

/// What the one asking is to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Effect {
    /// Send the request now: its units are spent.
    Send,
    /// Wait this long, then ask again.
    Wait(Duration),
    /// Nothing more.
    Done,
}

/// `event`, at `now`, and what comes of it.
pub(crate) fn step(allowance: &mut Allowance, event: Event, now: Duration) -> Effect {
    match event {
        Event::Asking(ask) => allowance.take_turn(ask, now),
        Event::Throttled { sent } => {
            let strikes = match allowance.standing {
                // It went before this hold began: the hold covers it already.
                Standing::Held { since, .. } if sent < since => return Effect::Done,
                Standing::Held { strikes, .. } => strikes.saturating_add(1),
                Standing::Clear => 1,
            };
            allowance.standing = Standing::Held { since: now, until: now + hold(strikes, now), strikes };
            Effect::Done
        }
        Event::Taken { sent } => {
            if let Standing::Held { since, .. } = allowance.standing
                && sent >= since
            {
                allowance.standing = Standing::Clear;
            }
            Effect::Done
        }
    }
}

impl Allowance {
    pub fn new(budget: Budget) -> Self {
        Self { budget, spent: VecDeque::new(), waiting: Vec::new(), asked: 0, standing: Standing::Clear }
    }

    /// A request of `priority` costing `units`, to go in its turn ([`Event::Asking`]).
    pub fn ask(&mut self, units: Units, priority: Priority) -> Ask {
        self.asked += 1;
        Ask { priority, number: self.asked, units: units.min(self.budget.limit(priority)) }
    }

    /// `ask` wants to go at `now`. It goes when there is room for it, spending its units, unless the
    /// API holds the account back; otherwise it waits.
    fn take_turn(&mut self, ask: Ask, now: Duration) -> Effect {
        while self.spent.front().is_some_and(|&(at, _)| at + self.budget.window <= now) {
            self.spent.pop_front();
        }
        let wait = match self.standing {
            Standing::Held { until, .. } if now < until => Some(until - now),
            Standing::Held { .. } | Standing::Clear => self.wait_for_room(ask, now),
        };
        self.waiting.retain(|waiting| waiting.number != ask.number);
        match wait {
            None => {
                self.spent.push_back((now, ask.units));
                Effect::Send
            }
            Some(how_long) => {
                self.waiting.push(ask);
                Effect::Wait(how_long)
            }
        }
    }

    /// How long until the window has room for `ask` and for those whose turn comes before it, as far
    /// as can be told at `now`; none when it has. A request costing all it may ever spend goes once
    /// nothing else is in the window.
    fn wait_for_room(&self, ask: Ask, now: Duration) -> Option<Duration> {
        let before: Units = self.waiting.iter().filter(|waiting| **waiting < ask).map(|waiting| waiting.units).sum();
        let wanted = before + ask.units;
        let limit = self.budget.limit(ask.priority);
        let mut left: Units = self.spent.iter().map(|&(_, spent)| spent).sum();
        if left + wanted <= limit {
            return None;
        }
        let leaves = |at: Duration| (at + self.budget.window).saturating_sub(now);
        for &(at, spent) in &self.spent {
            left -= spent;
            if left + wanted <= limit {
                return Some(leaves(at));
            }
        }
        // Those before it take all the room there is: they go once what went has left, and it after.
        Some(self.spent.back().map_or(BEAT, |&(at, _)| leaves(at).max(BEAT)))
    }
}

/// How long the API's `strikes`th refusal in a row, at `now`, holds an account back: a second,
/// doubling with each, up to [`LONGEST_HOLD`]. Plus part of a second, taken from the moment it
/// came, so that copies of Ore turned down together don't ask again together.
fn hold(strikes: u32, now: Duration) -> Duration {
    let doubled = Duration::from_secs(1 << strikes.saturating_sub(1).min(6));
    doubled.min(LONGEST_HOLD) + Duration::from_millis(u64::from(now.subsec_millis()))
}

/// An account's allowance of an API's quota, shared by everything that asks the API on the
/// account's behalf, and the timer it keeps time by. Every clone spends from the same allowance.
#[derive(Clone)]
pub(crate) struct Quota {
    allowance: Arc<Mutex<Allowance>>,
    timer: Arc<dyn Timer>,
}

/// When a request went: what the quota is told of the API's answer to it by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Sent(Duration);

impl Quota {
    pub fn new(budget: Budget, timer: Arc<dyn Timer>) -> Self {
        Self { allowance: Arc::new(Mutex::new(Allowance::new(budget))), timer }
    }

    /// Waits until a request of `priority` costing `units` may go, and spends them. Returns when it
    /// went.
    pub fn spend(&self, units: Units, priority: Priority) -> Sent {
        let ask = self.allowance().ask(units, priority);
        loop {
            match self.step(Event::Asking(ask)) {
                (Effect::Wait(how_long), _) => self.timer.wait(how_long),
                (Effect::Send | Effect::Done, now) => return Sent(now),
            }
        }
    }

    /// The API turned down the request that went at `sent`, for asking too much.
    pub fn throttled(&self, sent: Sent) {
        self.step(Event::Throttled { sent: sent.0 });
    }

    /// The API took the request that went at `sent`.
    pub fn taken(&self, sent: Sent) {
        self.step(Event::Taken { sent: sent.0 });
    }

    /// What comes of `event` now, and when that is.
    fn step(&self, event: Event) -> (Effect, Duration) {
        let mut allowance = self.allowance();
        // Read once the allowance is this thread's, so that what went is kept in the order it did.
        let now = self.timer.elapsed();
        (step(&mut allowance, event, now), now)
    }

    fn allowance(&self) -> MutexGuard<'_, Allowance> {
        self.allowance.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
pub(crate) mod testing;
#[cfg(test)]
mod tests;
