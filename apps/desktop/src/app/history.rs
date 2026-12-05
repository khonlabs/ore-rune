//! The changes the person made that can be taken back, newest last. ⌘Z takes back the newest; a
//! notice's Undo takes back the change it reports, whatever came after it. The store takes back
//! only what still stands of a change ([`MailStore::undo`]), so an older one never undoes a
//! newer one.
//!
//! [`MailStore::undo`]: ore_core::MailStore::undo

use std::collections::VecDeque;

use ore_core::Undo;

/// One change in the [`History`], for a notice to take back the change it reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ChangeId(u64);

#[derive(Debug, Default)]
pub(crate) struct History {
    /// Oldest first.
    changes: VecDeque<(ChangeId, Undo)>,
    /// How many changes were recorded, ever: each id is used once, emptied history or not.
    recorded: u64,
}

impl History {
    /// How many changes are kept to take back; past it, the oldest is let go.
    const KEPT: usize = 100;

    /// Keeps `undo`, what takes back the change just made.
    pub(crate) fn record(&mut self, undo: Undo) -> ChangeId {
        self.recorded += 1;
        let id = ChangeId(self.recorded);
        if self.changes.len() == Self::KEPT {
            self.changes.pop_front();
        }
        self.changes.push_back((id, undo));
        id
    }

    /// The newest change left to take back.
    pub(crate) fn latest(&self) -> Option<ChangeId> {
        self.changes.back().map(|(id, _)| *id)
    }

    /// The newest change, out of the history.
    pub(crate) fn take_latest(&mut self) -> Option<(ChangeId, Undo)> {
        self.changes.pop_back()
    }

    /// `change`, out of the history, while it is kept.
    pub(crate) fn take(&mut self, change: ChangeId) -> Option<Undo> {
        let at = self.changes.iter().position(|(id, _)| *id == change)?;
        self.changes.remove(at).map(|(_, undo)| undo)
    }

    /// Lets every change go: the mail they changed is no longer the mail open.
    pub(crate) fn clear(&mut self) {
        self.changes.clear();
    }
}

#[cfg(test)]
mod tests;
