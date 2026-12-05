use jiff::Timestamp;

use crate::MailboxId;

/// Stable identity of a message within one store.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MessageId(pub u64);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Address {
    /// The display name, empty when the sender gave none.
    pub name: String,
    pub email: String,
}

impl Address {
    pub fn new(name: impl Into<String>, email: impl Into<String>) -> Self {
        Self { name: name.into(), email: email.into() }
    }

    /// The name people recognise: the display name, or the address when there is none.
    pub fn display_name(&self) -> &str {
        if self.name.trim().is_empty() { &self.email } else { &self.name }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub id: MessageId,
    pub mailbox: MailboxId,
    pub from: Address,
    pub subject: String,
    /// The first line or so of the body, as list rows show it.
    pub preview: String,
    pub body: String,
    pub received: Timestamp,
    pub read: bool,
    pub flagged: bool,
}
