//! Mail scheduled on its server: the list and the reader say it waits until its time comes by the
//! clock ([`MailStore::scheduled_for`](ore_core::MailStore::scheduled_for)), so the window looks
//! again then, to say it no more. What its server then did with it comes with the next sync.

use ore_ui::format;

use crate::App;

impl App {
    /// Finds when the next message scheduled on a server goes. True when another is next than was,
    /// as when the last one's time has come.
    pub(crate) fn follow_scheduled(&mut self) -> bool {
        let next = self.store.next_scheduled(format::now());
        std::mem::replace(&mut self.next_scheduled, next) != next
    }
}

#[cfg(test)]
mod tests;
