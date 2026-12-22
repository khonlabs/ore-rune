use jiff::Timestamp;

use crate::{Category, MailboxId, MessageId};

/// A change the person asked for, in their terms. The store turns it into mechanics for each
/// message's account: archiving takes the Inbox label off a Gmail message but moves an IMAP one to
/// the folder whose role is Archive, whatever that folder is called.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MailIntent {
    pub action: Action,
    pub messages: Vec<MessageId>,
}

impl MailIntent {
    pub fn new(action: Action, messages: impl IntoIterator<Item = MessageId>) -> Self {
        Self { action, messages: messages.into_iter().collect() }
    }

    pub fn one(action: Action, message: MessageId) -> Self {
        Self { action, messages: vec![message] }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    MarkRead(bool),
    Flag(bool),
    /// Gmail's importance marker on or off: its account's Important label.
    MarkImportant(bool),
    /// Out of the inbox, kept: the Archive folder, or All Mail where mail has labels.
    Archive,
    Trash,
    /// Junk: also teaches the server's filter.
    MarkJunk,
    /// Back to the inbox: Not Junk, or out of Trash.
    MoveToInbox,
    /// Into `to`, a folder or label of the person's, out of where it was. With labels, `from` is the
    /// mailbox it was moved out of (the one being viewed), whose label comes off along with Inbox.
    /// Where the person points at any mailbox, [`crate::MailStore::move_to`] says which action it is.
    Move {
        to: MailboxId,
        from: Option<MailboxId>,
    },
    /// Labels on and off, leaving the rest (labels only).
    Labels {
        add: Vec<MailboxId>,
        remove: Vec<MailboxId>,
    },
    /// Out of the inbox until `until`, as Archive files it, then back in it unread
    /// ([`crate::MailStore::wake_snoozed`]).
    Snooze {
        until: Timestamp,
    },
    /// Muted, its conversation out of the inbox as Archive files it and kept out of it as more
    /// comes; or no longer muted, left where it is ([`crate::MailStore::keep_muted_out`]).
    Mute(bool),
    /// Into a tab of the Inbox, with all the mail of their senders, that comes and that is here,
    /// left where it is filed ([`crate::Account::sorted`]). Ore's alone: no server hears of it.
    Sort(Category),
    /// Gone for good, out of Trash or Junk: mail kept is thrown away first. Can't be undone.
    DeleteForever,
}

impl Action {
    /// Whether the action files messages somewhere else, as triage does: the notice that reports
    /// it offers Undo, and a provider waits out the undo window before the server hears of it.
    pub fn is_triage(&self) -> bool {
        matches!(
            self,
            Self::Archive
                | Self::Trash
                | Self::MarkJunk
                | Self::MoveToInbox
                | Self::Move { .. }
                | Self::Snooze { .. }
                | Self::Mute(true)
        )
    }

    /// Whether the action holds for a conversation only once it is done to every message of it. A
    /// conversation is in the Inbox, unread, flagged, important or under a label while any message of
    /// it is, as Gmail has it: what ends that goes on them all, those Ore has yet to hear of too
    /// ([`crate::MailStore::reach_brought`]); what starts it needs but one.
    pub fn needs_every_message(&self) -> bool {
        match self {
            Self::MarkRead(on) | Self::Mute(on) => *on,
            Self::Flag(on) | Self::MarkImportant(on) => !on,
            Self::Archive | Self::Trash | Self::MarkJunk | Self::Move { .. } | Self::Snooze { .. } => true,
            Self::Labels { remove, .. } => !remove.is_empty(),
            Self::MoveToInbox | Self::Sort(_) | Self::DeleteForever => false,
        }
    }

    /// Whether [`crate::MailStore::undo`] can take the action back.
    pub fn is_undoable(&self) -> bool {
        !matches!(self, Self::DeleteForever)
    }
}
