//! What changed in the store since it was last asked, for whatever keeps a copy of it (the
//! database) to change the same way. The store notes only which records changed; taking the
//! changes reads each record as it now stands, so a message read, flagged and archived within
//! one frame is written once, as it ended up.

use std::collections::{BTreeMap, BTreeSet};

use crate::{Account, AccountId, Body, Mailbox, Message, MessageId};

/// Which records changed since the changes were last taken, and the bodies that came meanwhile:
/// the store keeps no body itself, so each waits here until it is taken.
#[derive(Clone, Debug, Default)]
pub(super) struct Journal {
    pub accounts: BTreeSet<AccountId>,
    pub messages: BTreeSet<MessageId>,
    pub bodies: BTreeMap<MessageId, Body>,
}

/// An account as it now stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountRecord {
    /// Its place among the accounts, from the top of the sidebar.
    pub position: usize,
    pub account: Account,
    /// Its mailboxes, in sidebar order.
    pub mailboxes: Vec<Mailbox>,
}

/// The store's changes, each record as it last stood: an account with its mailboxes, a message,
/// a message gone for good, a body that came. Applying them in any order leaves a copy as the
/// store is, but for one rule: a record's account comes before it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    accounts: BTreeMap<AccountId, AccountRecord>,
    messages: BTreeMap<MessageId, Option<Message>>,
    bodies: BTreeMap<MessageId, Body>,
}

impl Changes {
    pub fn is_empty(&self) -> bool {
        self.accounts.is_empty() && self.messages.is_empty() && self.bodies.is_empty()
    }

    /// Accounts added or moved, as they now are.
    pub fn accounts(&self) -> impl Iterator<Item = &AccountRecord> {
        self.accounts.values()
    }

    /// Messages added or changed, as they now are.
    pub fn messages(&self) -> impl Iterator<Item = &Message> {
        self.messages.values().flatten()
    }

    /// Messages gone for good, with their bodies.
    pub fn removed(&self) -> impl Iterator<Item = MessageId> + '_ {
        self.messages.iter().filter(|(_, message)| message.is_none()).map(|(id, _)| *id)
    }

    /// Bodies that came, each for a message that is still there.
    pub fn bodies(&self) -> impl Iterator<Item = (MessageId, &Body)> {
        self.bodies.iter().map(|(id, body)| (*id, body))
    }

    /// The body of `message` among them, if one came.
    pub fn body(&self, message: MessageId) -> Option<&Body> {
        self.bodies.get(&message)
    }

    /// These changes followed by `later`: where both have a record, `later`'s stands, and a
    /// message gone for good takes its body with it. What a copy that missed some changes (a
    /// write that failed) needs to catch up.
    pub fn merge(&mut self, later: Changes) {
        self.accounts.extend(later.accounts);
        for (id, message) in later.messages {
            if message.is_none() {
                self.bodies.remove(&id);
            }
            self.messages.insert(id, message);
        }
        self.bodies.extend(later.bodies);
    }

    pub(super) fn record_account(&mut self, record: AccountRecord) {
        self.accounts.insert(record.account.id, record);
    }

    pub(super) fn record_message(&mut self, id: MessageId, message: Option<Message>) {
        self.messages.insert(id, message);
    }

    pub(super) fn record_body(&mut self, id: MessageId, body: Body) {
        self.bodies.insert(id, body);
    }
}

#[cfg(test)]
mod tests;
