//! Hearing that a Gmail account changed. Gmail tells of changes only through Google's messaging
//! service, which a desktop app has no address on, so the watch asks instead ([`ask_on`]): each time
//! it reads the number of the newest change in the account's history, and tells of the whole
//! account once that is past what the account's sessions have read and what it told of before. A
//! read that failed left what was told of unread, so that is told of again. One small question is
//! all a quiet account costs.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use ore_core::SyncScope;

use super::api::Api;
use super::history;
use crate::watch::ask_on;
use crate::{Unwatched, Watch, WatchHandle};

/// How far an account's history has been heard of. Shared between its sessions and its watch, so
/// that the watch tells only of what they haven't read.
#[derive(Clone, Default)]
pub(super) struct Heard(Arc<HeardTo>);

#[derive(Default)]
struct HeardTo {
    /// Read by a session.
    read: AtomicU64,
    /// Told of by the watch, and not known to have been left unread since.
    told: AtomicU64,
}

impl Heard {
    /// A session read the history up to `history`.
    pub fn read_to(&self, history: u64) {
        self.0.read.fetch_max(history, Ordering::Relaxed);
    }

    /// A session failed to read on: what was told of may be unread still.
    pub fn read_failed(&self) {
        self.0.told.store(0, Ordering::Relaxed);
    }

    /// Whether `history` is past what was read or told of before: it is told of from now on, so
    /// that a change is told of once, however long its reading takes.
    fn is_news(&self, history: u64) -> bool {
        history > self.0.read.load(Ordering::Relaxed) && self.0.told.fetch_max(history, Ordering::Relaxed) < history
    }
}

/// A watch of a Gmail account.
pub struct GmailWatch {
    api: Api,
    heard: Heard,
}

impl GmailWatch {
    pub(super) fn new(api: Api, heard: Heard) -> Self {
        Self { api, heard }
    }
}

impl Watch for GmailWatch {
    fn watch(&mut self, handle: &WatchHandle, news: &mut dyn FnMut(SyncScope)) -> Unwatched {
        ask_on(handle, news, || {
            let history = history::history_now(&self.api)?;
            Ok(if self.heard.is_news(history) { vec![SyncScope::Account] } else { Vec::new() })
        })
    }
}

#[cfg(test)]
mod tests;
