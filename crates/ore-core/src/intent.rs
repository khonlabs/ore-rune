use crate::MessageId;

/// A change the person asked for, in their terms. The store turns it into mechanics: archiving
/// moves the message to the mailbox whose role is [`Archive`](crate::MailboxRole::Archive),
/// whatever that mailbox is called.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MailIntent {
    SetRead { message: MessageId, read: bool },
    SetFlagged { message: MessageId, flagged: bool },
    Archive { message: MessageId },
}

impl MailIntent {
    /// The message this intent changes.
    pub fn message(self) -> MessageId {
        match self {
            Self::SetRead { message, .. } | Self::SetFlagged { message, .. } | Self::Archive { message } => message,
        }
    }
}
