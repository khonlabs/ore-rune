//! Snoozed mail: out of the inbox, archived, until the time the person chose, then back in it
//! unread, as Gmail brings it back, or as soon as someone writes to its conversation. Snoozing is
//! an [`Action::Snooze`] like any triage, so the server hears of it as an archive and ⌘Z takes it
//! back; the time to come back is kept here, on this computer, and comes when Ore is open then, or
//! as soon as it opens after. Any other triage of a snoozed message ends its snooze: the person put
//! it somewhere themselves. So does its server saying it is back in the inbox, thrown away, or in
//! another folder than the one it was set aside in, put there elsewhere.

use std::collections::HashMap;

use jiff::Timestamp;

use super::index::order_key;
use crate::{
    Action, MailIntent, MailStore, MailboxId, MailboxRole, Message, MessageId, Organization, StoreError, ThreadId,
};

impl MailStore {
    /// When message `id` comes back to its inbox, while it is snoozed.
    pub fn snoozed_until(&self, id: MessageId) -> Option<Timestamp> {
        self.snoozes.get(&id).copied()
    }

    /// When the next snoozed message comes back.
    pub fn snooze_due(&self) -> Option<Timestamp> {
        self.snoozes.values().min().copied()
    }

    /// Brings back each snoozed message due at `now` to its inbox, and marks the newest of each
    /// conversation unread, which makes the conversation so: the person had read the rest. Gives those
    /// brought back.
    pub fn wake_snoozed(&mut self, now: Timestamp) -> Vec<MessageId> {
        let due: Vec<MessageId> = self.snoozes.iter().filter(|&(_, &until)| until <= now).map(|(&id, _)| id).collect();
        let woken: Vec<MessageId> = due.into_iter().filter(|&id| self.bring_back(id, now)).collect();
        let mut newest: HashMap<ThreadId, &Message> = HashMap::new();
        for message in woken.iter().filter_map(|id| self.message(*id)) {
            let kept = newest.entry(message.thread).or_insert(message);
            if (message.received, message.id) > (kept.received, kept.id) {
                *kept = message;
            }
        }
        let unread = MailIntent::new(Action::MarkRead(false), newest.into_values().map(|message| message.id));
        // Each is here, brought back just now: nothing else refuses a mark.
        self.apply(&unread, now).ok();
        woken
    }

    /// Brings back, at `now`, what is snoozed of each conversation that one of `arrived` came to:
    /// mail from someone else that has just come, and is in its inbox. The conversation is back
    /// whole, and as the person left it: the message that came is what is new of it.
    pub fn wake_answered(&mut self, arrived: &[MessageId], now: Timestamp) {
        for &id in arrived {
            let Some(message) = self.message(id) else { continue };
            if self.is_theirs(message) || !self.lies_in(message, MailboxRole::Inbox) {
                continue;
            }
            let thread = message.thread;
            let members = self.threads.members(thread).iter();
            let snoozed: Vec<MessageId> = members.copied().filter(|id| self.snoozes.contains_key(id)).collect();
            for id in snoozed {
                self.bring_back(id, now);
            }
            self.forget_snoozed(thread);
        }
    }

    /// Ends message `id`'s snooze and puts it back in its inbox at `now`. False for one thrown away
    /// meanwhile, which stays where it is.
    fn bring_back(&mut self, id: MessageId, now: Timestamp) -> bool {
        let is_kept = self.message(id).is_some_and(|message| !self.is_discarded(message));
        // Its account has an inbox and the message is its own: nothing else refuses it. The snooze
        // ends after: it is why the person's own mail comes back too.
        let is_back = is_kept && self.apply(&MailIntent::one(Action::MoveToInbox, id), now).is_ok();
        self.set_snooze(id, None);
        is_back
    }

    /// The snoozed messages, newest first.
    pub(super) fn snoozed(&self) -> Vec<MessageId> {
        let mut snoozed: Vec<&Message> = self.snoozed_shown().collect();
        snoozed.sort_by_key(|message| order_key(message));
        snoozed.into_iter().map(|message| message.id).collect()
    }

    pub(super) fn unread_snoozed(&self) -> impl Iterator<Item = &Message> {
        self.snoozed_shown().filter(|message| !message.is_read())
    }

    /// Whether Snoozed shows `message`: snoozed, and not thrown away.
    pub(super) fn shows_snoozed(&self, message: &Message) -> bool {
        self.snoozes.contains_key(&message.id) && !self.is_discarded(message)
    }

    fn snoozed_shown(&self) -> impl Iterator<Item = &Message> {
        self.snoozes.keys().filter_map(|id| self.message(*id)).filter(|message| self.shows_snoozed(message))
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

    /// Ends message `id`'s snooze once it is back in its inbox, or thrown away: done elsewhere, on
    /// another device or the server's own page, the person has seen to it already.
    pub(super) fn end_snooze_if_filed(&mut self, id: MessageId) {
        let filed = |message: &&Message| self.lies_in(message, MailboxRole::Inbox) || self.is_discarded(message);
        if !self.snoozes.contains_key(&id) {
            return;
        }
        if let Some(thread) = self.message(id).filter(filed).map(|message| message.thread) {
            self.set_snooze(id, None);
            self.forget_snoozed(thread);
        }
    }

    /// Ends message `id`'s snooze once its server has it in another folder than `had`, and it shows
    /// there, out of Archive, where snoozing puts it: filed elsewhere, as filing it here does. A label
    /// put on mail or taken off leaves it set aside.
    pub(super) fn end_snooze_if_refiled(&mut self, id: MessageId, had: &[MailboxId]) {
        if !self.snoozes.contains_key(&id) || self.servers.copy(id).is_none_or(|copy| *copy.mailboxes == *had) {
            return;
        }
        let elsewhere = |message: &&Message| {
            let account = self.account(message.account);
            account.is_some_and(|account| account.organization == Organization::Folders)
                && !self.lies_in(message, MailboxRole::Archive)
        };
        if let Some(thread) = self.message(id).filter(elsewhere).map(|message| message.thread) {
            self.set_snooze(id, None);
            self.forget_snoozed(thread);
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
