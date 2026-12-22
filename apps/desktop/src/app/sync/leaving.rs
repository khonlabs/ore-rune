//! What syncing does as the person comes to Ore, turns from it, and closes it.
//!
//! Someone who comes back to Ore looks for what they did elsewhere: mail read on their phone, or
//! archived on Gmail's page. So each server that has to be asked is asked at once, and closely from
//! then on ([`Pace`]), and one that was out of reach is tried again. Someone who turns from Ore may
//! look elsewhere for what they did here, and isn't about to take it back: what they changed or
//! wrote goes to its server at once, its hold ended ([`MailStore::end_hold`]), but for a draft with
//! large files, which goes once its composer closes. Closing Ore, all of it goes before Ore does, or
//! it would wait until Ore opens again, maybe days later, mail read here staying unread everywhere
//! else.

use std::time::{Duration, Instant};

use ore_core::sync::{Event, State};
use ore_core::{MailStore, Timestamp};
use ore_sync::Pace;
use ore_ui::format;

use super::{Line, Stopped, Syncs};
use crate::App;

/// How long closing waits for the servers to take what changed here: long enough for one in reach,
/// and short enough not to hold up closing for one that isn't. What isn't taken by then goes when
/// Ore opens again.
const CLOSE_WAIT: Duration = Duration::from_secs(3);

impl Syncs {
    /// The person came to Ore's window at `now` (`here`), or turned from it. What to tell them.
    fn attend(&mut self, store: &mut MailStore, here: bool, now: Timestamp) -> Vec<String> {
        self.pace = if here { Pace::CLOSE } else { Pace::EASY };
        let paused = |line: &Line| matches!(line.syncing.state(), State::Paused { .. });
        if here && self.lines.values().any(paused) {
            self.servers.let_go();
        }
        let mut stopped = Vec::new();
        for (&account, line) in &mut self.lines {
            line.watcher.set_pace(self.pace);
            if here && paused(line) && line.handle(store, Event::Reconnect, now).is_err() {
                stopped.push(account);
            }
        }
        self.stop(store, stopped, now)
    }

    /// Has each account's server take what changed and was written here, and waits for their
    /// answers, until `deadline`.
    fn finish_changes(&mut self, store: &mut MailStore, deadline: Instant) {
        let now = format::now();
        store.end_hold(now);
        // Each is asked before any is waited for.
        self.lines.retain(|_, line| line.start_due(store, now).is_ok());
        for line in self.lines.values_mut() {
            line.finish_changes(store, deadline);
        }
    }
}

impl Line {
    /// Starts what came due by `now`.
    fn start_due(&mut self, store: &mut MailStore, now: Timestamp) -> Result<(), Stopped> {
        let job = self.syncing.wake(store, now);
        self.hand_over(store, job, now)
    }

    /// Takes in what the worker finishes until the account's server has answered for all that
    /// changed and was written here, can't for now, or `deadline` has come. What it is being asked
    /// is waited for even when nothing here is left waiting on it: the copy it keeps of a draft sent
    /// or thrown away since has to go from it again.
    fn finish_changes(&mut self, store: &mut MailStore, deadline: Instant) {
        while self.is_owed_an_answer(store) {
            let left = deadline.saturating_duration_since(rune::time::now());
            let Ok(done) = self.done.recv_timeout(left) else { return };
            let now = format::now();
            let turn = self.syncing.finished(store, done, now);
            // What changed again while its server was being asked waited behind that.
            store.end_hold(now);
            if self.hand_over(store, turn.job, now).and_then(|()| self.start_due(store, now)).is_err() {
                return;
            }
        }
    }

    /// Whether what its worker is at brings the server's answer for something done here, now or
    /// later in the pass under way.
    fn is_owed_an_answer(&self, store: &MailStore) -> bool {
        let state = self.syncing.state();
        let at_work = matches!(state, State::Working(_));
        state.is_asking() || at_work && store.has_unsent(self.syncing.account())
    }
}

impl App {
    /// The person came to Ore's window (`here`), or turned from it.
    pub(crate) fn attend(&mut self, here: bool) {
        let now = format::now();
        if !here {
            self.store.end_hold(now);
        }
        for problem in self.syncs.attend(&mut self.store, here, now) {
            self.tell(problem);
        }
    }

    /// Ore is closing: what changed here goes to its servers now, and closing waits a little for
    /// them to take it ([`CLOSE_WAIT`]).
    pub(crate) fn finish_changes(&mut self) {
        self.syncs.finish_changes(&mut self.store, rune::time::now() + CLOSE_WAIT);
    }
}

#[cfg(test)]
mod tests;
