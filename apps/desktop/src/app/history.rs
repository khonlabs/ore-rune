//! The changes the person made that can be taken back, newest last: changes to mail and to
//! calendars, and messages sent while they are held. ⌘Z takes back the newest; a notice's Undo
//! takes back the change it reports, whatever came after it. The store takes back only what still
//! stands of a change to mail ([`MailStore::undo`]), so an older one never undoes a newer one; a
//! change to calendars is dropped before its service hears of it, or reversed after
//! ([`CalendarStore::undo`]); a message sent leaves the history once it is on its way, past taking
//! back.
//!
//! [`MailStore::undo`]: ore_core::MailStore::undo
//! [`CalendarStore::undo`]: ore_calendar::CalendarStore::undo

use std::collections::VecDeque;

use ore_core::{OutboxId, Undo};

/// One change in the [`History`], for a notice to take back the change it reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ChangeId(u64);

/// What takes back one change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Change {
    /// A change to mail, which the store takes back.
    Mail(Undo),
    /// A message sent, held in the outbox for the person to take back.
    Send(OutboxId),
    /// A change to calendars, which their store takes back.
    Calendar(ore_calendar::Change),
}

#[derive(Debug, Default)]
pub(crate) struct History {
    /// Oldest first.
    changes: VecDeque<(ChangeId, Change)>,
    /// How many changes were recorded, ever: each id is used once, emptied history or not.
    recorded: u64,
}

impl History {
    /// How many changes are kept to take back; past it, the oldest is let go.
    const KEPT: usize = 100;

    /// Keeps `change`, what takes back the change just made.
    pub(crate) fn record(&mut self, change: Change) -> ChangeId {
        self.recorded += 1;
        let id = ChangeId(self.recorded);
        if self.changes.len() == Self::KEPT {
            self.changes.pop_front();
        }
        self.changes.push_back((id, change));
        id
    }

    /// The newest change left to take back.
    pub(crate) fn latest(&self) -> Option<ChangeId> {
        self.changes.back().map(|(id, _)| *id)
    }

    /// The newest change, out of the history.
    pub(crate) fn take_latest(&mut self) -> Option<(ChangeId, Change)> {
        self.changes.pop_back()
    }

    /// `change`, out of the history, while it is kept.
    pub(crate) fn take(&mut self, change: ChangeId) -> Option<Change> {
        let at = self.changes.iter().position(|(id, _)| *id == change)?;
        self.changes.remove(at).map(|(_, change)| change)
    }

    /// Lets go of the sending of message `message`, which is on its way, past taking back. Gives
    /// the change it was, for its notice to close.
    pub(crate) fn sent(&mut self, message: OutboxId) -> Option<ChangeId> {
        let at = self.changes.iter().position(|(_, change)| *change == Change::Send(message))?;
        self.changes.remove(at).map(|(id, _)| id)
    }

    /// Lets go of every change `gone` says has nothing left to take back. Gives them, for their
    /// notices to close.
    pub(crate) fn forget(&mut self, gone: impl Fn(&Change) -> bool) -> Vec<ChangeId> {
        let forgotten = self.changes.iter().filter(|(_, change)| gone(change)).map(|(id, _)| *id).collect();
        self.changes.retain(|(_, change)| !gone(change));
        forgotten
    }

    /// Lets every change go: the mail they changed is no longer the mail open.
    pub(crate) fn clear(&mut self) {
        self.changes.clear();
    }
}

#[cfg(test)]
mod tests;
