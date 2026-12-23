//! Snoozed mail coming back: when a snooze ends, its message returns to its inbox unread
//! ([`MailStore::wake_snoozed`](ore_core::MailStore::wake_snoozed)).

use ore_core::selection::Cause;
use ore_ui::format;

use crate::App;

impl App {
    /// Brings back the snoozed mail due. True when any came back.
    pub(crate) fn poll_snoozes(&mut self) -> bool {
        let at = format::now();
        if self.store.snooze_due().is_none_or(|due| due > at) {
            return false;
        }
        let stood = self.stood();
        let woken = !self.store.wake_snoozed(at).is_empty();
        // Back in the inbox, it is out of Snoozed.
        self.follow_change(stood, Cause::Elsewhere);
        woken
    }
}

#[cfg(test)]
mod tests;
