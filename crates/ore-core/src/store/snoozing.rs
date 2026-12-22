//! Snoozed mail: out of the inbox, archived, until the time the person chose, then back in it
//! unread, as Gmail brings it back. Snoozing is an [`Action::Snooze`] like any triage, so the
//! server hears of it as an archive and ⌘Z takes it back; the time to come back is kept here, on
//! this computer, and comes when Ore is open then, or as soon as it opens after. Any other triage
//! of a snoozed message ends its snooze: the person put it somewhere themselves. So does its
//! server saying it is back in the inbox, put there elsewhere.

use jiff::Timestamp;

use crate::{Action, MailIntent, MailStore, MailboxRole, MessageId, StoreError};

impl MailStore {
    /// When message `id` comes back to its inbox, while it is snoozed.
    pub fn snoozed_until(&self, id: MessageId) -> Option<Timestamp> {
        self.snoozes.get(&id).copied()
    }

    /// When the next snoozed message comes back.
    pub fn snooze_due(&self) -> Option<Timestamp> {
        self.snoozes.values().min().copied()
    }

    /// Brings back each snoozed message due at `now`: to its inbox, unread. One thrown away
    /// meanwhile stays where it is, its snooze over. Gives those brought back.
    pub fn wake_snoozed(&mut self, now: Timestamp) -> Vec<MessageId> {
        let due: Vec<MessageId> = self.snoozes.iter().filter(|&(_, &until)| until <= now).map(|(&id, _)| id).collect();
        let mut woken = Vec::new();
        for id in due {
            // Its account has an inbox and the message is its own: nothing else refuses these. The
            // snooze ends after them: it is why the person's own mail comes back too.
            let kept = self.message(id).is_some_and(|message| !self.is_discarded(message));
            let back = kept && self.apply(&MailIntent::one(Action::MoveToInbox, id), now).is_ok();
            if back && self.apply(&MailIntent::one(Action::MarkRead(false), id), now).is_ok() {
                woken.push(id);
            }
            self.set_snooze(id, None);
        }
        woken
    }

    /// The snoozed messages, newest first.
    pub(super) fn snoozed(&self) -> Vec<MessageId> {
        let mut ids = self.index.kept(&self.messages, &self.account_ids());
        ids.retain(|id| self.snoozes.contains_key(id));
        ids
    }

    /// Snoozes message `id` until `until`, or ends its snooze.
    pub(super) fn set_snooze(&mut self, id: MessageId, until: Option<Timestamp>) {
        let before = match until {
            Some(until) => self.snoozes.insert(id, until),
            None => self.snoozes.remove(&id),
        };
        if before != until {
            self.journal.messages.insert(id);
            self.revision += 1;
        }
    }

    /// Ends message `id`'s snooze once it is back in its inbox: put there elsewhere, on another
    /// device or the server's own page, the person has it back already.
    pub(super) fn end_snooze_if_back(&mut self, id: MessageId) {
        let back = self.snoozes.contains_key(&id)
            && self.message(id).is_some_and(|message| {
                message.mailboxes.iter().any(|m| self.mailbox(*m).is_some_and(|m| m.role == MailboxRole::Inbox))
            });
        if back {
            self.set_snooze(id, None);
        }
    }

    /// Takes back message `id`'s snooze as it was saved.
    pub(super) fn restore_snooze(&mut self, id: MessageId, until: Timestamp) -> Result<(), StoreError> {
        self.message(id).ok_or(StoreError::UnknownMessage(id))?;
        self.snoozes.insert(id, until);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
