//! Snoozed mail coming back: when a snooze ends, its message returns to its inbox unread
//! ([`MailStore::wake_snoozed`](ore_core::MailStore::wake_snoozed)), and the window wakes for the
//! next one.

use ore_core::selection::Event;
use ore_feature_message_list as message_list;
use ore_ui::format;
use rune::{Tx, WakeKey};

use crate::App;

/// The wake that brings snoozed mail back once its time comes.
const SNOOZE_DUE: WakeKey = WakeKey::new(10);

impl App {
    /// Brings back the snoozed mail due, and wakes the window when the next is. `now` is the
    /// window's clock. True when any came back.
    pub(crate) fn poll_snoozes(&mut self, now: f64, tx: &mut Tx) -> bool {
        let at = format::now();
        let woken = self.store.snooze_due().is_some_and(|due| due <= at) && {
            let fallback = self.selection.fallback(&message_list::chosen_rows(self));
            let woken = !self.store.wake_snoozed(at).is_empty();
            // Back in the inbox, it is out of Snoozed.
            self.choose(Event::Changed { fallback });
            woken
        };
        match self.store.snooze_due() {
            Some(due) => tx.wake_at_key(SNOOZE_DUE, now + at.duration_until(due).as_secs_f64().max(0.0)),
            None => tx.cancel_wake(SNOOZE_DUE),
        }
        woken
    }
}

#[cfg(test)]
mod tests;
