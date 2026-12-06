//! Hearing from an account's server without asking: a [`Watch`] waits on a connection of its own
//! for the server to say that something changed (IMAP IDLE), and tells of each change by the scope
//! it is in, for the account's syncing to read that scope next
//! ([`Event::Pushed`](ore_core::sync::Event::Pushed)).
//!
//! A watch runs on a thread of its own for as long as it can: until the server or the connection
//! fails, or the app stops it ([`Stop`]). Stopping hangs up whatever the watch waits on, so it
//! ends at once rather than when the server next speaks.

use std::mem;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use ore_core::{ServerError, SyncScope};
use ore_net::stream::HangUp;

/// What waits for an account's server to say what changes.
pub trait Watch: Send {
    /// Waits until `stop` is told to, or the server or the connection fails, calling `news` with
    /// the scope each change the server tells of is in: why it ended.
    fn watch(&mut self, stop: &Stop, news: &mut dyn FnMut(SyncScope)) -> Unwatched;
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

/// What stops a watch, from any thread. Each clone stops the same watch.
#[derive(Clone, Default)]
pub struct Stop(Arc<Mutex<Stopping>>);

/// Where stopping a watch stands.
#[derive(Default)]
enum Stopping {
    /// The watch goes on, waiting on nothing it can be hung up from yet.
    #[default]
    Going,
    /// The watch goes on, waiting on what this hangs up.
    Waiting(HangUp),
    Stopped,
}

impl Stop {
    pub fn new() -> Self {
        Self::default()
    }

    /// Stops the watch: what it waits on is hung up now, and it ends.
    pub fn stop(&self) {
        let stopping = mem::replace(&mut *self.lock(), Stopping::Stopped);
        // Hung up once let go of, so that the hang-up never waits on a watch looking meanwhile.
        if let Stopping::Waiting(hang_up) = stopping {
            hang_up.hang_up();
        }
    }

    pub fn is_stopped(&self) -> bool {
        matches!(*self.lock(), Stopping::Stopped)
    }

    /// Ends the watch's wait with `hang_up` once it is stopped, in place of any before: at once,
    /// when it is stopped already.
    pub fn hang_up_with(&self, hang_up: HangUp) {
        let mut stopping = self.lock();
        if let Stopping::Stopped = *stopping {
            drop(stopping);
            hang_up.hang_up();
        } else {
            *stopping = Stopping::Waiting(hang_up);
        }
    }

    fn lock(&self) -> MutexGuard<'_, Stopping> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests;
