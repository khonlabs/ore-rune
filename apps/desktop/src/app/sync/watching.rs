//! Hearing from each account's server unasked. Once a full pass has reached an account's server, a
//! watch of it ([`Watch`]) runs on a thread of its own: each change it tells of moves the account's
//! syncing on to read that scope ([`Ask::Pushed`]), so new mail
//! comes as it arrives rather than with the next full pass.
//!
//! While the account's syncing is paused, or waits for the person to sign in again, its server is
//! not watched: Ore asks it nothing then. Once the way to the server may have closed and opened
//! again, its watch is let go, its connection perhaps dead with nothing to say so, and the full pass
//! that comes then brings another. A watch that fails starts again once the next full pass
//! has reached the server, so a server that keeps letting go of it is tried once a pass, never in a
//! loop. One whose server never says what changes is not started again.

use std::collections::BTreeMap;
use std::io;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};

use ore_core::sync::mail::{Ask, Event, State};
use ore_core::{AccountId, MailStore, SyncScope, Timestamp};
use ore_sync::{Kept, Pace, Unwatched, Watch, WatchHandle};

use super::Syncs;
use crate::app::serving::Waking;
use crate::app::wake::Wake;

/// Whether each account's server is watched.
#[derive(Default)]
pub(super) struct Watchers(BTreeMap<AccountId, Watcher>);

/// Whether an account's server is watched.
pub(super) enum Watcher {
    /// Not watched: a watch starts once a full pass has reached the server, other than the one that
    /// ended at `after`, when there is an `after`.
    Off { after: Option<Timestamp> },
    /// Watched.
    On(Watching),
    /// The server never says what changes, or Ore can't watch that kind of server.
    Never,
}

/// A watch running on a thread of its own. Dropping it stops the watch.
pub(super) struct Watching {
    handle: WatchHandle,
    heard: Receiver<Heard>,
}

/// What a watch tells the window.
enum Heard {
    /// Something changed in this scope.
    News(SyncScope),
    /// The watch ended on its own, for this reason.
    Ended(Unwatched),
}

impl Syncs {
    /// Has each account's syncing read what its server told of by `now`, and starts or stops watching
    /// as its syncing allows.
    pub(super) fn follow_watches(&mut self, store: &mut MailStore, now: Timestamp) {
        self.watchers.0.retain(|account, _| self.mail.get(*account).is_some());
        for account in self.mail.accounts() {
            let watcher = self.watchers.0.entry(account).or_insert_with(Watcher::new);
            let Some(syncing) = self.mail.get(account) else { continue };
            for scope in watcher.take_news(syncing.state()) {
                self.mail.tell(store, account, Event::Asked(Ask::Pushed(scope)), now);
            }
            let Some(syncing) = self.mail.get(account) else { continue };
            let watch = || store.account(account).and_then(|account| self.servers.watch(account));
            watcher.follow(syncing.state(), watch, self.pace, &self.wake);
        }
    }
}

impl Watchers {
    /// Lets `account`'s watch go, its syncing standing in `state`.
    pub(super) fn let_go(&mut self, account: AccountId, state: &State) {
        if let Some(watcher) = self.0.get_mut(&account) {
            watcher.let_go(state);
        }
    }

    /// Has every watch ask at `pace` from now on.
    pub(super) fn set_pace(&self, pace: Pace) {
        self.0.values().for_each(|watcher| watcher.set_pace(pace));
    }

    /// Whether `account`'s server is watched.
    #[cfg(test)]
    pub(super) fn of(&self, account: AccountId) -> &Watcher {
        &self.0[&account]
    }
}

impl Watcher {
    /// An account's server, not watched until a full pass has reached it.
    fn new() -> Self {
        Self::Off { after: None }
    }

    /// The scopes the watch told of since last asked, the account's syncing standing in `state`. A
    /// watch that has ended is off from now on, or for good when its server never says.
    fn take_news(&mut self, state: &State) -> Vec<SyncScope> {
        let Self::On(watching) = self else { return Vec::new() };
        let mut news = Vec::new();
        let never = loop {
            match watching.heard.try_recv() {
                Ok(Heard::News(scope)) => news.push(scope),
                Ok(Heard::Ended(ended)) => break ended == Unwatched::Unsupported,
                Err(TryRecvError::Empty) => return news,
                // The thread went without a word: it panicked, which a later watch may not.
                Err(TryRecvError::Disconnected) => break false,
            }
        };
        *self = if never { Self::Never } else { Self::Off { after: state.synced_at() } };
        news
    }

    /// Starts or stops watching as the account's syncing in `state` allows: `watch` makes a watch
    /// of its server, which asks at `pace` where it has to, and wakes the window through `wake` each
    /// time it tells something.
    fn follow(&mut self, state: &State, watch: impl FnOnce() -> Option<Box<dyn Watch>>, pace: Pace, wake: &Wake) {
        match self {
            Self::On(_) if matches!(state, State::Paused { .. } | State::SignedOut) => {
                *self = Self::Off { after: None };
            }
            Self::Off { after } if state.synced_at().is_some() && state.synced_at() != *after => {
                *self = match watch() {
                    None => Self::Never,
                    // With no thread to give, the account is read a pass at a time, as one unwatched.
                    Some(watch) => {
                        Watching::start(watch, pace, wake).map_or(Self::Off { after: state.synced_at() }, Self::On)
                    }
                };
            }
            Self::On(_) | Self::Off { .. } | Self::Never => {}
        }
    }

    /// Lets the watch go, when there is one, the account's syncing standing in `state`: another starts
    /// once the next full pass has reached the server.
    fn let_go(&mut self, state: &State) {
        if let Self::On(_) = self {
            *self = Self::Off { after: state.synced_at() };
        }
    }

    /// Has the watch, when there is one, ask at `pace` from now on.
    fn set_pace(&self, pace: Pace) {
        if let Self::On(watching) = self {
            watching.handle.set_pace(pace);
        }
    }
}

impl Watching {
    /// Runs `watch` at `pace` on a thread of its own, which wakes the window through `wake` each time it
    /// tells something.
    fn start(mut watch: Box<dyn Watch>, pace: Pace, wake: &Wake) -> io::Result<Self> {
        let handle = WatchHandle::new(pace);
        let (tell, heard) = mpsc::channel();
        let teller = Teller { tell, wake: Waking(wake.clone()) };
        let held = handle.clone();
        rune::task::spawn("ore-watch", move || {
            let ended = watch.watch(&held, &mut |scope| teller.tell(Heard::News(scope)));
            teller.tell(Heard::Ended(ended));
        })?;
        Ok(Self { handle, heard })
    }
}

/// What a watch's thread holds. As it ends, however it ends, these go in this order: the window,
/// woken last, finds the watch no longer telling.
struct Teller {
    tell: Sender<Heard>,
    wake: Waking,
}

impl Teller {
    /// Tells the window `heard` and wakes it, while it still listens: a watch stopped was let go
    /// of.
    fn tell(&self, heard: Heard) {
        if self.tell.send(heard).is_ok() {
            self.wake.0.wake();
        }
    }
}

impl Drop for Watching {
    fn drop(&mut self) {
        self.handle.stop();
    }
}

#[cfg(test)]
mod tests;
