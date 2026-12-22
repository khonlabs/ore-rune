//! Hearing from an account's server without asking: a [`Watch`] waits on a connection of its own
//! for the server to say that something changed (IMAP IDLE), and tells of each change by the scope
//! it is in, for the account's syncing to read that scope next
//! ([`Event::Pushed`](ore_core::sync::Event::Pushed)).
//!
//! A server that never says so unasked (Gmail, Outlook, to an app with no address on the web) is
//! asked instead, every so often ([`ask_on`]): closely while the person is at Ore, where a change
//! they made elsewhere is one they look for, and at ease while they aren't ([`Pace`]). One that
//! says some of it unasked (Gmail, over IMAP) is waited on and asked by turns.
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
    /// It goes on: when it is to ask its server next, and what hangs up what it waits on, when that
    /// can be.
    Going {
        ask: Ask,
        hang_up: Option<HangUp>,
    },
    Stopped,
}

/// When a watch that asks its server is to ask it next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ask {
    /// Once it has waited as long as its pace has it wait.
    InTurn,
    AtOnce,
}

impl WatchHandle {
    /// What holds a watch yet to start, which asks at `pace`.
    pub fn new(pace: Pace) -> Self {
        let phase = Phase::Going { ask: Ask::InTurn, hang_up: None };
        Self(Arc::new(Shared { held: Mutex::new(Held { phase, pace }), turned: Condvar::new() }))
    }

    /// Stops the watch: what it waits on is hung up now, and it ends.
    pub fn stop(&self) {
        let phase = mem::replace(&mut self.lock().phase, Phase::Stopped);
        self.0.turned.notify_all();
        // Hung up once let go of, so that the hang-up never waits on a watch looking meanwhile.
        if let Phase::Going { hang_up: Some(hang_up), .. } = phase {
            hang_up.hang_up();
        }
    }

    pub fn is_stopped(&self) -> bool {
        matches!(self.lock().phase, Phase::Stopped)
    }

    /// Has the watch ask at `pace` from now on: at once, when that is closer than before. One that
    /// asks nothing, its server telling it unasked, goes on as it was.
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
        match &mut held.phase {
            Phase::Going { hang_up: before, .. } => *before = Some(hang_up),
            Phase::Stopped => {
                drop(held);
                hang_up.hang_up();
            }
        }
    }

    /// Has a watch that asks its server do so at once.
    pub(crate) fn want(&self) {
        if let Phase::Going { ask, .. } = &mut self.lock().phase {
            *ask = Ask::AtOnce;
            self.0.turned.notify_all();
        }
    }

    /// How much longer a watch that has waited `waited` since it last asked its server is to wait
    /// before it asks again: none when it is to ask now, or is stopped.
    pub(crate) fn left(&self, waited: Duration) -> Option<Duration> {
        let held = self.lock();
        let Pace(wait) = held.pace;
        match held.phase {
            Phase::Going { ask: Ask::InTurn, .. } => wait.checked_sub(waited).filter(|left| !left.is_zero()),
            Phase::Going { ask: Ask::AtOnce, .. } | Phase::Stopped => None,
        }
    }

    /// The watch asks its server now, and next in its turn. False when it is stopped, and is to ask
    /// nothing more.
    pub(crate) fn ask(&self) -> bool {
        self.lock().ask()
    }

    /// Waits until the watch is to ask its server again. False once it is stopped instead.
    pub(crate) fn wait(&self) -> bool {
        let held = self.lock();
        let Pace(wait) = held.pace;
        let in_turn = |held: &mut Held| matches!(held.phase, Phase::Going { ask: Ask::InTurn, .. });
        let (mut held, _) =
            self.0.turned.wait_timeout_while(held, wait, in_turn).unwrap_or_else(PoisonError::into_inner);
        held.ask()
    }

    fn lock(&self) -> MutexGuard<'_, Held> {
        self.0.held.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Held {
    /// The watch asks now, and next in its turn, unless it is stopped.
    fn ask(&mut self) -> bool {
        match &mut self.phase {
            Phase::Going { ask, .. } => {
                *ask = Ask::InTurn;
                true
            }
            Phase::Stopped => false,
        }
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
