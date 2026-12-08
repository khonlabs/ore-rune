//! Keeping an account's requests to a web API within the quota the API gives one person's account:
//! so many units in any minute, counted over the minute just gone. Each request costs units by
//! what it asks, and a batch the sum of the requests in it. A request turned down still costs
//! what it would have.
//!
//! Every request an account makes of the API, from whichever of its workers, spends from one
//! [`Quota`]. A request the minute just gone has no room for waits until enough of that minute
//! has passed. Ore spends a little under the quota ([`Budget::under`]), because its clock and the
//! API's differ by the time a request takes to arrive. If the API turns a request down for asking
//! too much all the same (the person's other copies of Ore asked meanwhile), every request of the
//! account is held back for a while, as the API asks: a second at first, twice as long each time
//! in a row ([`Standing::Held`]). The request turned down is asked again after the hold, up to
//! [`TRIES`] times in all.
//!
//! The quota keeps time by a [`Timer`] the app gives it, and waits on the worker that asks.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};

use jiff::{SignedDuration, Timestamp};

/// Units of a quota.
pub(crate) type Units = u32;

/// How many times a request is asked in all while the API turns it down for asking too much. The
/// holds before the last try come to half a minute.
pub(crate) const TRIES: u32 = 6;

/// The longest one refusal holds an account's requests back: past the minute the API counts over.
const LONGEST_HOLD: SignedDuration = SignedDuration::from_secs(64);

/// What tells the time and waits it out: the app's clock, or a test's.
pub trait Timer: Send + Sync {
    fn now(&self) -> Timestamp;

    /// Waits `how_long` on the thread that asks.
    fn wait(&self, how_long: SignedDuration);
}

/// What Ore lets an account spend of an API's quota in any `window`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Budget {
    pub units: Units,
    pub window: SignedDuration,
}

impl Budget {
    /// Ore's budget under a quota of `quota` units a minute: nine tenths of it.
    pub const fn under(quota: Units) -> Self {
        Self { units: quota / 10 * 9, window: SignedDuration::from_mins(1) }
    }
}

/// What an account has spent of an API's quota within the budget's window, and whether the API
/// is holding it back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Allowance {
    budget: Budget,
    /// What went within the window, oldest first: when, and for how many units.
    spent: VecDeque<(Timestamp, Units)>,
    standing: Standing,
}

impl Allowance {
    pub fn new(budget: Budget) -> Self {
        Self { budget, spent: VecDeque::new(), standing: Standing::Clear }
    }
}

/// Whether the API is holding an account's requests back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Standing {
    /// It takes whatever the budget lets go.
    Clear,
    /// It turned down a request that went at or after `since` for asking too much, the `strikes`th
    /// time in a row: nothing goes before `until`. A request sent since then that the API takes
    /// clears the hold.
    Held { since: Timestamp, until: Timestamp, strikes: u32 },
}

/// What happened to an account's allowance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Event {
    /// A request costing this much is waiting to go.
    Asking(Units),
    /// The API turned down a request that went at `sent`, for asking too much.
    Throttled { sent: Timestamp },
    /// The API took a request that went at `sent`: its answer was anything but that it asked too
    /// much.
    Taken { sent: Timestamp },
}

/// What the one asking is to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Effect {
    /// Send the request now: its units are spent.
    Send,
    /// Wait this long, then ask again.
    Wait(SignedDuration),
    /// Nothing more.
    Done,
}

/// `event`, at `now`, and what comes of it.
pub(crate) fn step(allowance: &mut Allowance, event: Event, now: Timestamp) -> Effect {
    match event {
        Event::Asking(units) => ask(allowance, units, now),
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

/// A request costing `units` asking to go at `now`. It goes when the window has room for it,
/// spending them, unless the API holds the account back; otherwise it waits until the window has
/// room. A request costing more than the whole budget goes once nothing else is in the window.
fn ask(allowance: &mut Allowance, units: Units, now: Timestamp) -> Effect {
    let Budget { units: budget, window } = allowance.budget;
    while allowance.spent.front().is_some_and(|&(at, _)| at + window <= now) {
        allowance.spent.pop_front();
    }
    if let Standing::Held { until, .. } = allowance.standing
        && now < until
    {
        return Effect::Wait(until.duration_since(now));
    }
    let units = units.min(budget);
    let mut left: Units = allowance.spent.iter().map(|&(_, spent)| spent).sum();
    if left + units <= budget {
        allowance.spent.push_back((now, units));
        return Effect::Send;
    }
    for &(at, spent) in &allowance.spent {
        left -= spent;
        if left + units <= budget {
            return Effect::Wait((at + window).duration_since(now));
        }
    }
    // Not reached: the window never holds more than the budget, so it has room once all of it
    // has left.
    Effect::Wait(window)
}

/// How long the API's `strikes`th refusal in a row, at `now`, holds an account back: a second,
/// doubling with each, up to [`LONGEST_HOLD`]. Plus part of a second, taken from the moment it
/// came, so that copies of Ore turned down together don't ask again together.
fn hold(strikes: u32, now: Timestamp) -> SignedDuration {
    let doubled = SignedDuration::from_secs(1_i64 << strikes.saturating_sub(1).min(6));
    let spread = SignedDuration::from_millis(i64::from(now.subsec_nanosecond().unsigned_abs() / 1_000_000));
    doubled.min(LONGEST_HOLD) + spread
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
pub(crate) struct Sent(Timestamp);

impl Quota {
    pub fn new(budget: Budget, timer: Arc<dyn Timer>) -> Self {
        Self { allowance: Arc::new(Mutex::new(Allowance::new(budget))), timer }
    }

    /// Waits until a request costing `units` may go, and spends them. Returns when it went.
    pub fn spend(&self, units: Units) -> Sent {
        loop {
            let now = self.timer.now();
            match self.step(Event::Asking(units), now) {
                Effect::Wait(how_long) => self.timer.wait(how_long),
                Effect::Send | Effect::Done => return Sent(now),
            }
        }
    }

    /// The API turned down the request that went at `sent`, for asking too much.
    pub fn throttled(&self, sent: Sent) {
        self.step(Event::Throttled { sent: sent.0 }, self.timer.now());
    }

    /// The API took the request that went at `sent`.
    pub fn taken(&self, sent: Sent) {
        self.step(Event::Taken { sent: sent.0 }, self.timer.now());
    }

    fn step(&self, event: Event, now: Timestamp) -> Effect {
        step(&mut self.allowance.lock().unwrap_or_else(PoisonError::into_inner), event, now)
    }
}

#[cfg(test)]
pub(crate) mod testing;
#[cfg(test)]
mod tests;
