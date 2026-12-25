//! Muted conversations, as Gmail mutes them: muting archives a conversation, and whatever comes
//! to it after skips the inbox, archived as it arrives, without a word to the person. Mail
//! written to the person alone still comes in: a conversation that turns to them is theirs again.
//! Muting is an [`Action::Mute`] like any triage, so the server hears of it as an archive and ⌘Z
//! takes it back, with whatever it kept out of the inbox meanwhile; that the conversation is muted is
//! kept here, on this computer, on its messages: it is muted while any of them is, and one that goes
//! leaves its muting to another.

use jiff::Timestamp;

use crate::{
    Action, Applied, Likeness, MailIntent, MailStore, MailboxRole, Message, MessageId, Organization, StoreError,
};

impl MailStore {
    /// Whether the conversation of message `id` is muted.
    pub fn is_muted(&self, id: MessageId) -> bool {
        let Some(message) = self.message(id) else { return false };
        self.mutes.contains(&id) || self.threads.members(message.thread).iter().any(|m| self.mutes.contains(m))
    }

    /// Keeps what `applied` brought to muted conversations out of the inbox, at `now`: each such
    /// message filed in its inbox is muted with its conversation and archived, and is no new mail.
    /// Mail written to the person alone comes in as any other, and what another device moved to the
    /// inbox stays there.
    pub fn keep_muted_out(&mut self, applied: Applied, now: Timestamp) -> Applied {
        let mut quieted = Vec::new();
        for &id in applied.inserted.iter().chain(&applied.arrived) {
            let Some(message) = self.message(id) else { continue };
            if self.mutes.contains(&id)
                || !self.is_muted(id)
                || !self.lies_in(message, MailboxRole::Inbox)
                || self.to_them_alone(message)
                || self.was_here_before(message, &applied.inserted)
            {
                continue;
            }
            // The message is the store's own and its account has an archive or All Mail: nothing
            // else refuses an archive.
            if self.apply(&MailIntent::one(Action::Mute(true), id), now).is_ok() {
                quieted.push(id);
            }
        }
        let Applied { inserted, mut arrived } = applied;
        arrived.retain(|id| !quieted.contains(id));
        Applied { inserted, arrived }
    }

    /// Lets what came of message `id`'s conversation while it was muted into the inbox it was kept
    /// out of, at `now`: the person took muting it back, and it is muted no more. One thrown away or
    /// snoozed since, or filed in another folder, stays as it is.
    pub(super) fn let_muted_in(&mut self, id: MessageId, now: Timestamp) {
        let Some(thread) = self.message(id).map(|message| message.thread) else { return };
        for id in self.threads.members(thread).to_vec() {
            if !self.mutes.contains(&id) {
                continue;
            }
            self.set_muted(id, false);
            let Some((message, account)) =
                self.message(id).and_then(|message| Some((message, self.account(message.account)?)))
            else {
                continue;
            };
            let as_kept_out = match account.organization {
                Organization::Folders => self.lies_in(message, MailboxRole::Archive),
                Organization::Labels => !self.is_discarded(message),
            };
            // An account that mail was kept out of the inbox of has one: nothing else refuses it.
            if as_kept_out
                && self.snoozed_until(id).is_none()
                && let Ok(in_inbox) = self.placement_after(&Action::MoveToInbox, message, account, now)
            {
                self.place(id, &in_inbox, now);
            }
        }
    }

    /// Has the conversation of `gone`, a message no longer here, stay muted if that was. Junk is asked
    /// last of all to say so, as Ore opened again takes its word for no conversation it is of.
    pub(super) fn pass_mute_on(&mut self, gone: &Message) {
        if !self.mutes.remove(&gone.id) {
            return;
        }
        let members = self.threads.members(gone.thread).iter().copied();
        let is_junk = |id: &MessageId| self.message(*id).is_some_and(|message| self.is_junk(message));
        if let Some(heir) = members.min_by_key(is_junk) {
            self.set_muted(heir, true);
        }
    }

    /// Whether message `id` is all there is of its conversation.
    pub(super) fn is_alone(&self, id: MessageId) -> bool {
        self.message(id).is_some_and(|message| self.threads.members(message.thread).len() == 1)
    }

    /// Mutes message `id`, or ends its muting.
    pub(super) fn set_muted(&mut self, id: MessageId, muted: bool) {
        let changed = if muted { self.mutes.insert(id) } else { self.mutes.remove(&id) };
        if changed {
            self.journal.messages.insert(id);
            self.revision += 1;
        }
    }

    /// Takes back message `id`'s muting as it was saved.
    pub(super) fn restore_mute(&mut self, id: MessageId) -> Result<(), StoreError> {
        self.message(id).ok_or(StoreError::UnknownMessage(id))?;
        self.mutes.insert(id);
        Ok(())
    }

    /// Whether `message`, one of those that `came`, is one of its conversation that was here already, by the
    /// name its server had for it where it was. One that came beside it is another copy of new mail.
    fn was_here_before(&self, message: &Message, came: &[MessageId]) -> bool {
        let others = self.threads.members(message.thread).iter();
        let others = others.filter(|other| **other != message.id && !came.contains(other));
        let likeness = Likeness::of(message);
        others.filter_map(|other| self.message(*other)).any(|other| Likeness::of(other) == likeness)
    }

    /// Whether `message` is written to the person and no one else.
    fn to_them_alone(&self, message: &Message) -> bool {
        let Some(account) = self.account(message.account) else { return false };
        message.cc.is_empty() && matches!(&message.to[..], [only] if account.owns(&only.email))
    }
}

#[cfg(test)]
mod tests;
