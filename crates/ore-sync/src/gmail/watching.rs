//! Hearing that a Gmail account changed. Gmail tells of changes only through Google's messaging
//! service, which a desktop app has no address on, so the watch asks instead ([`ask_on`]): each time
//! it reads the number of the newest change in the account's history, and tells of the whole
//! account once that is past what the account's sessions have read and what it told of before. One
//! small question is all a quiet account costs.
//!
//! A change told of may be unread still once a session has asked for it: the read failed, or the
//! history didn't show its record yet, which its number may run ahead of ([`history`]). The first is
//! told of again whenever it happens, and the second once more, since some numbers have no record
//! that ever shows.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use ore_core::SyncScope;

use super::api::Api;
use super::history;
use crate::watch::ask_on;
use crate::{Unwatched, Watch, WatchHandle};

/// How far an account's history has been heard of. Shared between its sessions and its watch, so
/// that the watch tells only of what they haven't read.
#[derive(Clone, Default)]
pub(super) struct Heard(Arc<Mutex<HeardTo>>);

#[derive(Default)]
struct HeardTo {
    /// The number of the last change a session read.
    read: u64,
    told: Told,
}

/// What the watch told of last, by its number in the history.
#[derive(Clone, Copy, Default)]
enum Told {
    /// Nothing that isn't to be told of again.
    #[default]
    Nothing,
    /// A change no session has asked for since.
    Once(u64),
    /// A change a session has asked for since, and found no record of.
    Unseen(u64),
    /// The same, told of once more.
    Again(u64),
}

impl Heard {
    /// A session read the history as far as the change numbered `history`, the last it shows.
    pub fn read_to(&self, history: u64) {
        let mut heard = self.lock();
        heard.read = heard.read.max(history);
        if let Told::Once(told) = heard.told
            && told > heard.read
        {
            heard.told = Told::Unseen(told);
        }
    }

    /// A session failed to read on: what was told of may be unread still.
    pub fn read_failed(&self) {
        self.lock().told = Told::Nothing;
    }

    /// Whether the change numbered `history` is to be told of: it counts as told of from now on, so
    /// that its reading may take however long it does.
    fn is_news(&self, history: u64) -> bool {
        let mut heard = self.lock();
        let told = match heard.told {
            _ if history <= heard.read => return false,
            Told::Once(told) | Told::Again(told) if history <= told => return false,
            Told::Unseen(told) if history <= told => Told::Again(told),
            _ => Told::Once(history),
        };
        heard.told = told;
        true
    }

    fn lock(&self) -> MutexGuard<'_, HeardTo> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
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
