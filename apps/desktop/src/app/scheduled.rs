//! Mail scheduled on its server: the list and the reader say it waits until its time comes by the
//! clock ([`MailStore::scheduled_for`](ore_core::MailStore::scheduled_for)), so the window wakes
//! then to say it no more. What its server then did with it comes with the next sync.

use ore_ui::format;
use rune::{Tx, WakeKey};

use crate::App;

/// The wake that has the window look again once the next message scheduled on a server goes.
const SCHEDULED_DUE: WakeKey = WakeKey::new(12);

impl App {
    /// Wakes the window when the next message scheduled on a server goes. `now` is the window's
    /// clock. True when another is next than was, as when the last one's time has come.
    pub(crate) fn follow_scheduled(&mut self, now: f64, tx: &mut Tx) -> bool {
        let at = format::now();
        let next = self.store.next_scheduled(at);
        match next {
            Some(due) => tx.wake_at_key(SCHEDULED_DUE, now + at.duration_until(due).as_secs_f64().max(0.0)),
            None => tx.cancel_wake(SCHEDULED_DUE),
        }
        std::mem::replace(&mut self.next_scheduled, next) != next
    }
}

#[cfg(test)]
mod tests;
