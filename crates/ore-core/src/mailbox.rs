/// Stable identity of a mailbox within one store.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MailboxId(pub u64);

/// What a mailbox is for. Behaviour keys off the role, never off a mailbox's display name, so a
/// provider that calls its archive "All Mail" still archives into it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MailboxRole {
    Inbox,
    Drafts,
    Sent,
    Archive,
    Trash,
    /// A folder or label the person made.
    Custom,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mailbox {
    pub id: MailboxId,
    pub role: MailboxRole,
    pub name: String,
}

impl Mailbox {
    pub fn new(id: MailboxId, role: MailboxRole, name: impl Into<String>) -> Self {
        Self { id, role, name: name.into() }
    }
}
