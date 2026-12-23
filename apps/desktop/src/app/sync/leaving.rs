//! What syncing does as the person comes to Ore, turns from it, and closes it.
//!
//! Someone who comes back to Ore looks for what they did elsewhere: mail read on their phone, or
//! archived on Gmail's page. So each server that has to be asked is asked at once, and closely from
//! then on ([`Pace`]), and one that was out of reach is tried again. Someone who turns from Ore may
//! look elsewhere for what they did here, and isn't about to take it back: what they changed or
//! wrote goes to its server at once, its hold ended ([`MailStore::end_hold`]), but for a draft with
//! large files, which goes once its composer closes, and for a change to a calendar, whose guests
//! are told of it by email: its hold runs out, a few seconds later. Closing Ore, all of it goes
//! before Ore does, or it would wait until Ore opens again, maybe days later, mail read here staying
//! unread everywhere else, and a meeting made here known to no one.
//!
//! What a server refuses as Ore closes, no one is left to be told: it is undone here and saved like
//! any other, a draft refused waits in the Outbox with why, and a change to an event is asked again
//! when Ore opens ([`Stage::reopened`]), its refusal told then.
//!
//! [`Stage::reopened`]: ore_calendar::request::Stage::reopened

use std::time::{Duration, Instant};

use ore_calendar::CalendarStore;
use ore_core::sync::{Event, State};
use ore_core::{MailStore, Timestamp};
use ore_sync::Pace;
use ore_ui::format;

use super::{Line, Stopped, Syncs, Taken};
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

    /// Has each account's server, and its calendar service, take what changed and was written here,
    /// and takes in what their workers finish until each has answered for all of it, can't for now, or
    /// `deadline` has come. They are waited for together, so one that says nothing keeps no other's
    /// from being asked.
    fn finish_changes(&mut self, store: &mut MailStore, calendars: &mut CalendarStore, deadline: Instant) {
        loop {
            // Counted before the look, so that what finishes during it is looked at next.
            let calls = self.wake.calls();
            let now = format::now();
            self.lines.retain(|_, line| line.finish_changes(store, now).is_ok());
            let is_owed = self.lines.values().any(|line| line.is_owed_an_answer(store))
                | self.calendars.finish_changes(calendars, now);
            if !is_owed || !self.wake.wait_past(calls, deadline) {
                return;
            }
        }
    }
}

impl Line {
    /// Takes in what the worker finished by `now`, then hands it what changed or was written here,
    /// none of it held any longer.
    fn finish_changes(&mut self, store: &mut MailStore, now: Timestamp) -> Result<(), Stopped> {
        self.take_finished(store, now, &mut Taken::default())?;
        // After it, for what changed again while its server was being asked waited behind that.
        store.end_hold(now);
        self.start_due(store, now).map(drop)
    }

    /// Whether what its worker is at brings the server's answer for something done here, now or
    /// later in the pass under way. What is being handed over is waited for even when nothing here
    /// is left waiting on it: the copy the server keeps of a draft sent or thrown away since has to go
    /// from it again.
    fn is_owed_an_answer(&self, store: &MailStore) -> bool {
        let at_work = matches!(self.syncing.state(), State::Working(_));
        self.syncing.is_handing_over() || at_work && store.has_unsent(self.syncing.account())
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
        self.syncs.finish_changes(&mut self.store, &mut self.calendars, rune::time::now() + CLOSE_WAIT);
    }
}

#[cfg(test)]
mod tests;
