//! Reaching the servers anew once the way to them may have opened again: the computer woke from
//! sleep, or its network came up or changed.
//!
//! A connection made before then may be dead, and nothing says so: the server's word that it closed
//! never came, or went to a computer asleep. So none of those is used again. The ones kept for the
//! next request are let go ([`Servers::let_go`](super::Servers::let_go)), so is each watch, which
//! would wait on in vain ([`Watchers::let_go`](super::watching::Watchers::let_go)), and each account
//! is checked whole: what a watch missed comes with that.

use ore_calendar::CalendarStore;
use ore_core::sync::Event;
use ore_core::{MailStore, Timestamp};
use ore_sync::Kept;
use ore_ui::format;
use rune::{NetworkStatus, PowerEvent, Tx};

use super::Syncs;
use crate::App;

impl Syncs {
    /// The way to each server and calendar service may have opened again at `now`.
    fn reconnect(&mut self, store: &mut MailStore, calendars: &mut CalendarStore, now: Timestamp) {
        self.servers.let_go();
        for (account, syncing) in self.mail.kept() {
            self.watchers.let_go(account, syncing.state());
        }
        self.mail.tell_all(store, &Event::Reconnect, now);
        self.calendars.lines.tell_all(calendars, &Event::Reconnect, now);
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
        self.syncs.reconnect(&mut self.store, &mut self.calendars, now);
    }
}

#[cfg(test)]
mod tests;
