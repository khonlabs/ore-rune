//! Reaching the servers anew once the way to them may have opened again: the computer woke from
//! sleep, or its network came up or changed.
//!
//! A connection made before then may be dead, and nothing says so: the server's word that it closed
//! never came, or went to a computer asleep. So none of those is used again. The ones kept for the
//! next request are let go ([`Servers::let_go`](super::Servers::let_go)), so is each watch, which
//! would wait on in vain ([`Watcher::let_go`](super::watching::Watcher::let_go)), and each account
//! is checked whole: what a watch missed comes with that.

use ore_calendar::CalendarStore;
use ore_core::sync::Event;
use ore_core::{MailStore, Timestamp};
use ore_ui::format;
use rune::{NetworkStatus, PowerEvent, Tx};

use super::Syncs;
use crate::App;

impl Syncs {
    /// The way to each server and calendar service may have opened again at `now`. What to tell the
    /// person.
    fn reconnect(&mut self, store: &mut MailStore, calendars: &mut CalendarStore, now: Timestamp) -> Vec<String> {
        self.servers.let_go();
        for line in self.lines.values_mut() {
            line.watcher.let_go(line.syncing.state());
        }
        let mut problems = self.tell_all(store, Event::Reconnect, now);
        problems.extend(self.calendars.tell_all(store, calendars, &ore_calendar::sync::Event::Reconnect, now));
        problems
    }
}

impl App {
    /// The machine woke from sleep, or is about to.
    pub(crate) fn power(&mut self, event: PowerEvent, _: &mut Tx) {
        if let PowerEvent::DidWake { .. } = event {
            self.reconnect(format::now());
        }
    }

    /// The network came up, went or changed, and is now as `status` says.
    pub(crate) fn network(&mut self, status: NetworkStatus, _: &mut Tx) {
        if status.is_online() {
            self.reconnect(format::now());
        }
    }

    /// The way to each server and calendar service may have opened again at `now`.
    pub(super) fn reconnect(&mut self, now: Timestamp) {
        for problem in self.syncs.reconnect(&mut self.store, &mut self.calendars, now) {
            self.tell(problem);
        }
    }
}

#[cfg(test)]
mod tests;
