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

use ore_core::selection::Event;
use ore_core::{OutboxId, Undo};
use ore_ui::format;

use crate::App;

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

    /// Has taking `change` back take back `more` too, what the same change did to mail that came
    /// after it. Nothing once the change is let go of.
    pub(crate) fn join(&mut self, change: ChangeId, more: Undo) {
        if let Some((_, Change::Mail(undo))) = self.changes.iter_mut().find(|(id, _)| *id == change) {
            undo.join(more);
        }
    }

    /// Lets go of every change `gone` says has nothing left to take back. Gives them, for their
    /// notices to close.
    pub(crate) fn forget(&mut self, gone: impl Fn(&Change) -> bool) -> Vec<ChangeId> {
        let forgotten = self.changes.iter().filter(|(_, change)| gone(change)).map(|(id, _)| *id).collect();
        self.changes.retain(|(_, change)| !gone(change));
        forgotten
    }

    /// Lets go of the newest changes for as long as the newest is `stuck`, one that can't be taken
    /// back with nothing newer left to take back first. Gives them, for their notices to close.
    pub(crate) fn forget_newest(&mut self, stuck: impl Fn(&Change) -> bool) -> Vec<ChangeId> {
        let mut forgotten = Vec::new();
        while let Some((id, _)) = self.changes.pop_back_if(|(_, change)| stuck(change)) {
            forgotten.push(id);
        }
        forgotten
    }

    /// Lets every change go: the mail they changed is no longer the mail open.
    pub(crate) fn clear(&mut self) {
        self.changes.clear();
    }
}

impl App {
    /// Takes back the newest change, if one is left to take back: ⌘Z. `now` is the clock, for
    /// the notice that reported the change to close.
    pub(crate) fn undo(&mut self, now: f64) -> bool {
        let Some((change, undo)) = self.history.take_latest() else { return false };
        self.take_back(change, undo, now);
        true
    }

    /// Takes back `change`, which a notice reports, whatever came after it: the notice's Undo.
    pub(crate) fn undo_change(&mut self, change: ChangeId, now: f64) {
        match self.history.take(change) {
            Some(undo) => self.take_back(change, undo, now),
            // Let go of long since: there is nothing left to take back.
            None => self.notices.withdraw(change, now),
        }
    }

    fn take_back(&mut self, change: ChangeId, undo: Change, now: f64) {
        match undo {
            Change::Mail(undo) => self.take_back_mail(change, &undo, now),
            Change::Send(message) => self.unsend(message, change, now),
            Change::Calendar(calendars) => self.take_back_calendars(change, &calendars, now),
        }
    }

    fn take_back_mail(&mut self, change: ChangeId, undo: &Undo, now: f64) {
        self.store.undo(undo, format::now());
        self.threads_unchanged(change);
        self.notices.withdraw(change, now);
        // What the change took away is back, chosen again where it was, and as it was: being
        // shown again doesn't read it.
        let back = undo.messages().map(|message| self.store.goes_on_as(message)).collect();
        self.choose_quietly(Event::These(back));
    }
}

#[cfg(test)]
mod tests;
