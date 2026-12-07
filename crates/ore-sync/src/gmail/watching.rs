//! Hearing that a Gmail account changed. Gmail tells of changes only through Google's messaging
//! service, which a desktop app has no address on, so the watch asks instead: every [`ASK_EVERY`]
//! it reads the number of the newest change in the account's history, and tells of the whole
//! account once that is past what the account's sessions have read and what it told of before.
//! One question is all a quiet account costs.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

use ore_core::SyncScope;
use ore_net::stream::HangUp;

use super::api::Api;
use super::reading;
use crate::{Stop, Unwatched, Watch};

/// How long a watch waits between questions: new mail comes within it, at the cost of one small
/// request each time.
const ASK_EVERY: Duration = Duration::from_secs(45);

/// How far an account's history has been heard of: read by its sessions, or told of by its watch.
/// Shared between them, so that the watch tells only of what they haven't read.
#[derive(Clone, Default)]
pub(super) struct Heard(Arc<AtomicU64>);

impl Heard {
    /// A session read the history up to `history`.
    pub fn read_to(&self, history: u64) {
        self.0.fetch_max(history, Ordering::Relaxed);
    }

    /// Whether `history` is past what was heard of before: it is heard of from now on, so that a
    /// change is told of once, however long its reading takes.
    fn is_news(&self, history: u64) -> bool {
        self.0.fetch_max(history, Ordering::Relaxed) < history
    }
}

/// A watch of a Gmail account.
pub struct GmailWatch {
    api: Api,
    heard: Heard,
    /// How long it waits between questions.
    every: Duration,
}

impl GmailWatch {
    pub(super) fn new(api: Api, heard: Heard) -> Self {
        Self { api, heard, every: ASK_EVERY }
    }
}

impl Watch for GmailWatch {
    fn watch(&mut self, stop: &Stop, news: &mut dyn FnMut(SyncScope)) -> Unwatched {
        let (hang_up, hung_up) = mpsc::channel();
        // Sending fails only once the watch has ended: nothing waits to be hung up then.
        stop.hang_up_with(HangUp::new(move || hang_up.send(()).unwrap_or_default()));
        loop {
            match hung_up.recv_timeout(self.every) {
                Err(RecvTimeoutError::Timeout) => {}
                Ok(()) | Err(RecvTimeoutError::Disconnected) => return Unwatched::Stopped,
            }
            match reading::history_now(&self.api) {
                Ok(history) if self.heard.is_news(history) => news(SyncScope::Account),
                Ok(_) => {}
                Err(err) => return Unwatched::Failed(err),
            }
        }
    }
}

#[cfg(test)]
mod tests;
