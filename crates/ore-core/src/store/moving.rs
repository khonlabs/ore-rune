//! Moving mail to a mailbox the person points at: where messages can go ([`MailStore::move_targets`]),
//! what picking one of those does ([`MailStore::move_to`]), and what letting go of mail on one does
//! ([`MailStore::file_into`]). Pointing at a mailbox with a part of its own says what that part
//! does: in Trash mail is thrown away, in Junk the server's filter learns of it. How far into the
//! conversations they lie in such a change goes is [`MailStore::reach`]'s, however it is asked for.

use crate::{Action, MailIntent, MailStore, Mailbox, MailboxId, MailboxRole, Message, MessageId, Scope};

impl MailStore {
    /// The mailboxes `messages` can be moved to together, in sidebar order: their account's that
    /// take moved mail ([`MailboxRole::takes_moved_mail`]), but not one every message is in
    /// already. None when they are of more than one account, as each is moved among its own
    /// account's mailboxes, or when there are none.
    pub fn move_targets<'a>(&'a self, messages: &[&'a Message]) -> Vec<&'a Mailbox> {
        let Some(first) = messages.first() else { return Vec::new() };
        self.mailboxes_of(first.account).filter(|mailbox| takes(mailbox, messages)).collect()
    }

    /// Moving `messages` to `to` from the `open` scope: where mail has labels, the open mailbox's
    /// comes off them as they leave that mailbox for the other.
    pub fn move_to(&self, messages: &[MessageId], to: MailboxId, open: Scope) -> MailIntent {
        let holds = |mailbox: MailboxId| {
            messages.iter().filter_map(|id| self.message(*id)).any(|message| message.mailboxes.contains(&mailbox))
        };
        let from = match open {
            Scope::Mailbox(open) if holds(open) => Some(open),
            _ => None,
        };
        MailIntent::new(Action::Move { to, from }, messages.iter().copied())
    }

    /// What letting go of `messages`, carried out of the `open` scope, on mailbox `to` does: what
    /// its role says is done to mail that goes there, as the command of that name does it, and to a
    /// folder or label of the person's, Move to…. `conversation` is the whole conversation each
    /// lies in, as [`reach`](Self::reach) takes it. `None` where they can't be moved together
    /// ([`move_targets`](Self::move_targets)), or nothing would change.
    pub fn file_into(
        &self,
        messages: &[MessageId],
        to: MailboxId,
        open: Scope,
        conversation: &[MessageId],
    ) -> Option<MailIntent> {
        let mailbox = self.mailbox(to)?;
        let carried: Vec<&Message> = messages.iter().filter_map(|id| self.message(*id)).collect();
        if !takes(mailbox, &carried) {
            return None;
        }
        let ids: Vec<MessageId> = carried.iter().map(|message| message.id).collect();
        let filed = |action: Action| {
            let reached = self.reach(&action, &ids, conversation);
            MailIntent::new(action, reached)
        };
        let intent = match mailbox.role {
            MailboxRole::Inbox => filed(Action::MoveToInbox),
            MailboxRole::Archive => filed(Action::Archive),
            MailboxRole::Junk => filed(Action::MarkJunk),
            MailboxRole::Trash => filed(Action::Trash),
            MailboxRole::Custom => self.move_to(&ids, to, open),
            MailboxRole::Flagged
            | MailboxRole::Important
            | MailboxRole::Drafts
            | MailboxRole::Sent
            | MailboxRole::AllMail => return None,
        };
        self.would_change(&intent).then_some(intent)
    }

    /// The messages `action` on `messages` goes on, as Gmail's go on a conversation whole, each
    /// once; `conversation` is the whole conversation each lies in, where its row does
    /// ([`Gathering::marked_together`](crate::Gathering::marked_together)). A mark (read,
    /// important) and Trash go on all of it, so a conversation thrown away takes the person's
    /// replies with it and leaves no row in Sent, though not a draft of an answer still being
    /// written; taking it out of the Inbox (archive, snooze, mute) goes on `messages` and on
    /// whatever of it is in an Inbox, so a conversation chosen in Sent or under a label leaves the
    /// Inbox too; anything else on `messages` alone.
    pub fn reach(&self, action: &Action, messages: &[MessageId], conversation: &[MessageId]) -> Vec<MessageId> {
        let with: &dyn Fn(&Message) -> bool = match action {
            Action::MarkRead(_) | Action::MarkImportant(_) => return conversation.to_vec(),
            Action::Trash => &|message| !self.lies_in(message, MailboxRole::Drafts),
            Action::Archive | Action::Snooze { .. } | Action::Mute(_) => {
                &|message| self.lies_in(message, MailboxRole::Inbox)
            }
            _ => return messages.to_vec(),
        };
        let mut reach = messages.to_vec();
        for &id in conversation {
            if !reach.contains(&id) && self.message(id).is_some_and(with) {
                reach.push(id);
            }
        }
        reach
    }
}

/// Whether `mailbox` takes `messages` moved together: it is of the account of each, takes moved mail
/// and doesn't hold them all already.
fn takes(mailbox: &Mailbox, messages: &[&Message]) -> bool {
    mailbox.role.takes_moved_mail()
        && messages.iter().all(|message| message.account == mailbox.account)
        && !messages.iter().all(|message| message.mailboxes.contains(&mailbox.id))
}

#[cfg(test)]
mod tests;
