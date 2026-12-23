use crate::{AccountId, MailboxId, RemoteMailboxId};

/// What a mailbox is for. Behaviour keys off the role, never off a mailbox's display name, so a
/// provider that calls its archive "All Mail" still archives into it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MailboxRole {
    Inbox,
    /// Every flagged message of the account (Gmail's Starred). Its contents follow the flag.
    Flagged,
    /// Gmail's Important label.
    Important,
    Drafts,
    Sent,
    Archive,
    /// Every message of the account outside Trash and Junk. Its contents follow from the others.
    AllMail,
    Junk,
    Trash,
    /// A folder or label the person made.
    Custom,
}

impl MailboxRole {
    /// The role's name, as the sidebar shows a mailbox with that role.
    pub fn title(self) -> &'static str {
        match self {
            Self::Inbox => "Inbox",
            Self::Flagged => "Flagged",
            Self::Important => "Important",
            Self::Drafts => "Drafts",
            Self::Sent => "Sent",
            Self::Archive => "Archive",
            Self::AllMail => "All Mail",
            Self::Junk => "Junk",
            Self::Trash => "Trash",
            Self::Custom => "Folder",
        }
    }

    /// Whether the mailbox's contents follow from the rest of the account rather than from where
    /// messages are filed: nothing is ever filed in All Mail or Flagged.
    pub fn is_derived(self) -> bool {
        matches!(self, Self::Flagged | Self::AllMail)
    }

    /// Whether the person can move mail here. Not into a mailbox whose contents follow from the
    /// rest (All Mail, Flagged) or from a mark (Important), nor where mail comes by being written
    /// or sent (Drafts, Sent).
    pub fn takes_moved_mail(self) -> bool {
        match self {
            Self::Inbox | Self::Archive | Self::Junk | Self::Trash | Self::Custom => true,
            Self::Flagged | Self::Important | Self::Drafts | Self::Sent | Self::AllMail => false,
        }
    }

    /// Whether mail moved out of the mailbox leaves it where mail has labels. What the person wrote
    /// stays in Drafts and Sent whatever else it wears: Gmail never takes either off.
    pub fn lets_mail_out(self) -> bool {
        !matches!(self, Self::Drafts | Self::Sent)
    }

    /// Where mail filed here lies thrown away; none where it is kept. A folder may lie in one of these
    /// itself: [`Mailbox::discarded`].
    pub fn discarded(self) -> Option<Discarded> {
        match self {
            Self::Junk => Some(Discarded::Junk),
            Self::Trash => Some(Discarded::Trash),
            _ => None,
        }
    }
}

/// Where mail thrown away lies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Discarded {
    Junk,
    Trash,
}

/// How many of some messages wear a label: what Label as… shows beside it, a check for all and a
/// dash for some.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Labeled {
    Every,
    Some,
    No,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mailbox {
    pub id: MailboxId,
    pub account: AccountId,
    pub role: MailboxRole,
    /// The provider's name for it; the sidebar shows [`Mailbox::title`].
    pub name: String,
    /// Where it sits under its parents, e.g. `["Projects", "2026"]`; empty for a top-level system
    /// mailbox.
    pub path: Vec<String>,
    /// Of a folder of the person's own thrown away with the mail in it: whether it lies in Junk or in
    /// Trash.
    pub within: Option<Discarded>,
    /// The server's name for it, once the server has listed it; `None` for one known here alone.
    pub remote: Option<RemoteMailboxId>,
}

impl Mailbox {
    pub fn new(id: MailboxId, account: AccountId, role: MailboxRole, name: impl Into<String>) -> Self {
        let name = name.into();
        let path = if role == MailboxRole::Custom { vec![name.clone()] } else { Vec::new() };
        Self { id, account, role, name, path, within: None, remote: None }
    }

    /// A custom mailbox under parents: `["Projects", "2026"]` is named "2026".
    pub fn nested(id: MailboxId, account: AccountId, path: Vec<String>) -> Self {
        let name = path.last().cloned().unwrap_or_default();
        Self { id, account, role: MailboxRole::Custom, name, path, within: None, remote: None }
    }

    /// Where mail filed in it lies thrown away, out of the person's way: it stays out of All Mail, the
    /// unified scopes and conversations. None where it is kept.
    pub fn discarded(&self) -> Option<Discarded> {
        self.role.discarded().or(self.within)
    }

    /// Whether the person can move mail here ([`MailboxRole::takes_moved_mail`]): not into a folder
    /// thrown away, which would throw it away with it.
    pub fn takes_moved_mail(&self) -> bool {
        self.role.takes_moved_mail() && self.within.is_none()
    }

    /// The name the sidebar shows: a system mailbox by its role, whatever the server calls it, so
    /// every account's inbox reads "Inbox"; a custom one by its own name.
    pub fn title(&self) -> &str {
        if self.role == MailboxRole::Custom { &self.name } else { self.role.title() }
    }

    /// How far it is indented under its parents.
    pub fn depth(&self) -> usize {
        self.path.len().saturating_sub(1)
    }
}
