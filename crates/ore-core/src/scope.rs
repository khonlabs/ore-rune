use crate::{MailboxId, MailboxRole};

/// What the message list shows: the sidebar's selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Scope {
    /// Every account's inbox, together.
    AllInboxes,
    /// Every flagged message outside Trash and Junk, across accounts.
    Flagged,
    /// Every account's Sent, together.
    AllSent,
    /// Every message outside Trash and Junk, across accounts.
    AllMail,
    /// One mailbox of one account.
    Mailbox(MailboxId),
}

impl Scope {
    /// The title of a scope that spans accounts; `None` for one mailbox, which takes its own.
    pub fn unified_title(self) -> Option<&'static str> {
        match self {
            Self::AllInboxes => Some("All Inboxes"),
            Self::Flagged => Some("Flagged"),
            Self::AllSent => Some("All Sent"),
            Self::AllMail => Some("All Mail"),
            Self::Mailbox(_) => None,
        }
    }

    /// The role every account's mailbox stands for in a unified scope.
    pub(crate) fn unified_role(self) -> Option<MailboxRole> {
        match self {
            Self::AllInboxes => Some(MailboxRole::Inbox),
            Self::AllSent => Some(MailboxRole::Sent),
            Self::Flagged | Self::AllMail | Self::Mailbox(_) => None,
        }
    }
}
