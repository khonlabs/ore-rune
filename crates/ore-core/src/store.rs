use std::collections::HashMap;
use std::fmt;

use crate::{MailIntent, Mailbox, MailboxId, MailboxRole, Message, MessageId};

#[cfg(test)]
mod tests;

/// Why the store refused to build or to apply an intent. The store is unchanged after an error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoreError {
    DuplicateMailbox(MailboxId),
    DuplicateMessage(MessageId),
    UnknownMailbox(MailboxId),
    UnknownMessage(MessageId),
    NoMailboxWithRole(MailboxRole),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DuplicateMailbox(id) => write!(f, "mailbox {} appears more than once", id.0),
            Self::DuplicateMessage(id) => write!(f, "message {} appears more than once", id.0),
            Self::UnknownMailbox(id) => write!(f, "no mailbox with id {}", id.0),
            Self::UnknownMessage(id) => write!(f, "no message with id {}", id.0),
            Self::NoMailboxWithRole(role) => write!(f, "no mailbox has the {role:?} role"),
        }
    }
}

impl std::error::Error for StoreError {}

/// The local copy of every mailbox and message: the only place the UI reads mail from.
///
/// Each mailbox keeps its message ids newest first, so a list asks for a slice and looks rows up
/// by id, in O(1), however long the mailbox is.
#[derive(Clone, Debug, Default)]
pub struct MailStore {
    mailboxes: Vec<Mailbox>,
    messages: HashMap<MessageId, Message>,
    by_mailbox: HashMap<MailboxId, Vec<MessageId>>,
}

impl MailStore {
    /// A store over `mailboxes`, in the order given (the order the sidebar shows), and
    /// `messages`, each of which must live in one of them.
    pub fn new(mailboxes: Vec<Mailbox>, messages: Vec<Message>) -> Result<Self, StoreError> {
        let mut by_mailbox: HashMap<MailboxId, Vec<MessageId>> = HashMap::with_capacity(mailboxes.len());
        for mailbox in &mailboxes {
            if by_mailbox.insert(mailbox.id, Vec::new()).is_some() {
                return Err(StoreError::DuplicateMailbox(mailbox.id));
            }
        }
        let mut by_id = HashMap::with_capacity(messages.len());
        for message in messages {
            let ids = by_mailbox.get_mut(&message.mailbox).ok_or(StoreError::UnknownMailbox(message.mailbox))?;
            ids.push(message.id);
            let id = message.id;
            if by_id.insert(id, message).is_some() {
                return Err(StoreError::DuplicateMessage(id));
            }
        }
        for ids in by_mailbox.values_mut() {
            sort_newest_first(ids, &by_id);
        }
        Ok(Self { mailboxes, messages: by_id, by_mailbox })
    }

    pub fn mailboxes(&self) -> &[Mailbox] {
        &self.mailboxes
    }

    pub fn mailbox(&self, id: MailboxId) -> Option<&Mailbox> {
        self.mailboxes.iter().find(|m| m.id == id)
    }

    /// The first mailbox with `role`, in sidebar order.
    pub fn mailbox_with_role(&self, role: MailboxRole) -> Option<&Mailbox> {
        self.mailboxes.iter().find(|m| m.role == role)
    }

    /// The messages in `mailbox`, newest first; empty for a mailbox the store doesn't have.
    pub fn messages_in(&self, mailbox: MailboxId) -> &[MessageId] {
        self.by_mailbox.get(&mailbox).map_or(&[], Vec::as_slice)
    }

    pub fn message(&self, id: MessageId) -> Option<&Message> {
        self.messages.get(&id)
    }

    pub fn unread_count(&self, mailbox: MailboxId) -> usize {
        self.messages_in(mailbox).iter().filter(|id| self.messages.get(id).is_some_and(|m| !m.read)).count()
    }

    /// Carries out `intent`. Applying an intent that is already true (reading a read message,
    /// archiving an archived one) succeeds and changes nothing.
    pub fn apply(&mut self, intent: MailIntent) -> Result<(), StoreError> {
        let id = intent.message();
        let message = self.messages.get_mut(&id).ok_or(StoreError::UnknownMessage(id))?;
        match intent {
            MailIntent::SetRead { read, .. } => message.read = read,
            MailIntent::SetFlagged { flagged, .. } => message.flagged = flagged,
            MailIntent::Archive { .. } => {
                let archive = self
                    .mailboxes
                    .iter()
                    .find(|m| m.role == MailboxRole::Archive)
                    .ok_or(StoreError::NoMailboxWithRole(MailboxRole::Archive))?
                    .id;
                let from = message.mailbox;
                if from != archive {
                    message.mailbox = archive;
                    self.move_id(id, from, archive);
                }
            }
        }
        Ok(())
    }

    fn move_id(&mut self, id: MessageId, from: MailboxId, to: MailboxId) {
        if let Some(ids) = self.by_mailbox.get_mut(&from) {
            ids.retain(|m| *m != id);
        }
        if let Some(ids) = self.by_mailbox.get_mut(&to) {
            ids.push(id);
            sort_newest_first(ids, &self.messages);
        }
    }
}

/// Newest first; equal times fall back to the higher id first, so the order never depends on
/// insertion order.
fn sort_newest_first(ids: &mut [MessageId], messages: &HashMap<MessageId, Message>) {
    ids.sort_by(|a, b| {
        let at = messages.get(a).map(|m| m.received);
        let bt = messages.get(b).map(|m| m.received);
        bt.cmp(&at).then(b.cmp(a))
    });
}
