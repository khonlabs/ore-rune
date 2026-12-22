//! Hearing from an account's server without asking: a [`Watch`] waits on a connection of its own
//! for the server to say that something changed (IMAP IDLE), and tells of each change by the scope
//! it is in, for the account's syncing to read that scope next
//! ([`Event::Pushed`](ore_core::sync::Event::Pushed)).
//!
//! A server that never says so unasked (Gmail, Outlook, to an app with no address on the web) is
//! asked instead, every so often ([`ask_on`]): closely while the person is at Ore, where a change
//! they made elsewhere is one they look for, and at ease while they aren't ([`Pace`]).
//!
//! A watch runs on a thread of its own for as long as it can: until the server or the connection
//! fails, or the app stops it ([`WatchHandle`]). Stopping hangs up whatever the watch waits on, so
//! it ends at once rather than when the server next speaks.

use std::mem;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use ore_core::{ServerError, SyncScope};
use ore_net::stream::HangUp;

/// What waits for an account's server to say what changes.
pub trait Watch: Send {
    /// Waits until `handle` stops it, or the server or the connection fails, calling `news` with
    /// the scope each change the server tells of is in: why it ended.
    fn watch(&mut self, handle: &WatchHandle, news: &mut dyn FnMut(SyncScope)) -> Unwatched;
}

/// Why a watch ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unwatched {
    /// It was stopped.
    Stopped,
    /// The server doesn't say when anything changes: no watch of it would do better.
    Unsupported,
    /// The server or the connection failed, for this reason: a later watch may do better.
    Failed(ServerError),
}

/// How long a watch that has to ask its server waits between questions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Pace(Duration);

impl Pace {
    /// While the person is at Ore: what they read, file or flag elsewhere shows here in moments.
    pub const CLOSE: Self = Self(Duration::from_secs(15));
    /// While they aren't: new mail is told of within it.
    pub const EASY: Self = Self(Duration::from_secs(45));

    pub const fn every(wait: Duration) -> Self {
        Self(wait)
    }

    /// How long it waits between questions.
    pub(crate) fn wait(self) -> Duration {
        self.0
    }
}

/// What holds a watch, from any thread: stops it, and sets how often it asks. Each clone holds the
/// same watch.
#[derive(Clone)]
pub struct WatchHandle(Arc<Shared>);

struct Shared {
    held: Mutex<Held>,
    /// Told each time what a watch between questions waits for may have come.
    turned: Condvar,
}

struct Held {
    phase: Phase,
    pace: Pace,
}

/// Where a watch stands.
enum Phase {
    /// It goes on, waiting on nothing it can be hung up from.
    Going,
    /// It goes on, and is to ask its server at once.
    Wanted,
    /// It goes on, waiting on what this hangs up.
    Waiting(HangUp),
    Stopped,
}

impl WatchHandle {
    /// What holds a watch yet to start, which asks at `pace`.
    pub fn new(pace: Pace) -> Self {
        Self(Arc::new(Shared { held: Mutex::new(Held { phase: Phase::Going, pace }), turned: Condvar::new() }))
    }

    /// Stops the watch: what it waits on is hung up now, and it ends.
    pub fn stop(&self) {
        let phase = mem::replace(&mut self.lock().phase, Phase::Stopped);
        self.0.turned.notify_all();
        // Hung up once let go of, so that the hang-up never waits on a watch looking meanwhile.
        if let Phase::Waiting(hang_up) = phase {
            hang_up.hang_up();
        }
    }

    pub fn is_stopped(&self) -> bool {
        matches!(self.lock().phase, Phase::Stopped)
    }

    /// Has the watch ask at `pace` from now on: at once, when that is closer than before. One its
    /// server tells unasked goes on as it was.
    pub fn set_pace(&self, pace: Pace) {
        let mut held = self.lock();
        let closer = pace < held.pace;
        held.pace = pace;
        drop(held);
        if closer {
            self.want();
        }
    }

    /// How often the watch asks where it has to, now.
    pub(crate) fn pace(&self) -> Pace {
        self.lock().pace
    }

    /// Ends the watch's wait with `hang_up` once it is stopped, in place of any before: at once,
    /// when it is stopped already.
    pub fn hang_up_with(&self, hang_up: HangUp) {
        let mut held = self.lock();
        if let Phase::Stopped = held.phase {
            drop(held);
            hang_up.hang_up();
        } else {
            held.phase = Phase::Waiting(hang_up);
        }
    }

    /// Has a watch that asks its server do so at once.
    pub(crate) fn want(&self) {
        let mut held = self.lock();
        if let Phase::Going = held.phase {
            held.phase = Phase::Wanted;
            self.0.turned.notify_all();
        }
    }

    /// Waits until the watch is to ask its server again. False once it is stopped instead.
    pub(crate) fn wait(&self) -> bool {
        let held = self.lock();
        let Pace(wait) = held.pace;
        let going = |held: &mut Held| matches!(held.phase, Phase::Going);
        let (mut held, _) = self.0.turned.wait_timeout_while(held, wait, going).unwrap_or_else(PoisonError::into_inner);
        if let Phase::Wanted = held.phase {
            held.phase = Phase::Going;
        }
        !matches!(held.phase, Phase::Stopped)
    }

    fn lock(&self) -> MutexGuard<'_, Held> {
        self.0.held.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Watches a server that says nothing unasked: asks it with `look` which scopes changed, at the
/// pace `handle` sets, and tells `news` of each, until the watch is stopped or the server turns it
/// away. A question that doesn't get through is let be, and the next one asked in its turn: the
/// account's syncing tells the person when their server stays out of reach.
pub(crate) fn ask_on(
    handle: &WatchHandle,
    news: &mut dyn FnMut(SyncScope),
    mut look: impl FnMut() -> Result<Vec<SyncScope>, ServerError>,
) -> Unwatched {
    while handle.wait() {
        match look() {
            Ok(changed) => changed.into_iter().for_each(&mut *news),
            Err(ServerError::Unavailable(_)) => {}
            Err(error) => return Unwatched::Failed(error),
        }
    }
    Unwatched::Stopped
}

#[cfg(test)]
mod tests;
