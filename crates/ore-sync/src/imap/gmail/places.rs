//! Gmail's folders and labels in the store's terms. Gmail's IMAP server shows each label as a
//! folder: its own places, marked for what each is for (`\Sent`, `\Important`), the person's
//! labels by name, nested by `/`, and All Mail, which holds every message outside Spam and Trash.
//! Each folder is a mailbox of the account. A message is read from All Mail, Trash or Spam
//! ([`Folder`]), and filed in each mailbox its labels name (X-GM-LABELS): Gmail's own as it writes
//! them (`\Inbox`), the person's as their folders are named.
//!
//! The person chooses which labels Gmail shows over IMAP. A label on a message that names no
//! folder Ore was shown has the folders listed again, once; one still unlisted is hidden from IMAP,
//! and is passed over until the folders are listed afresh.

use std::collections::{BTreeSet, HashSet};

use ore_core::{MailboxRole, RemoteMailbox, RemoteMailboxId, ServerError};
use ore_imap::{ListItem, Selected};

use super::super::folders::{self, MARKS};
use super::super::link::{Choose, Dial, Link};

/// What Gmail marks its folders with: the special uses of RFC 6154, and Important (RFC 8457).
const GMAIL_MARKS: [(&str, MailboxRole); 8] =
    [MARKS[0], MARKS[1], MARKS[2], MARKS[3], MARKS[4], MARKS[5], MARKS[6], ("\\Important", MailboxRole::Important)];

/// Gmail's own labels, any case, and the role of the mailbox each files a message in: none for
/// those that file it in no mailbox of its own (Starred follows the flag, All Mail holds all).
const GMAILS_OWN: [(&str, Option<MailboxRole>); 11] = [
    ("\\Inbox", Some(MailboxRole::Inbox)),
    ("\\Important", Some(MailboxRole::Important)),
    ("\\Sent", Some(MailboxRole::Sent)),
    ("\\Draft", Some(MailboxRole::Drafts)),
    ("\\Drafts", Some(MailboxRole::Drafts)),
    ("\\Spam", Some(MailboxRole::Junk)),
    ("\\Junk", Some(MailboxRole::Junk)),
    ("\\Trash", Some(MailboxRole::Trash)),
    ("\\Starred", None),
    ("\\Flagged", None),
    ("\\All", None),
];

/// A folder a message is read from: every message is in one of them, and only one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Folder {
    /// Every message outside Spam and Trash.
    All,
    Trash,
    Spam,
}

impl Folder {
    /// In the order they are read.
    pub const ALL: [Self; 3] = [Self::All, Self::Trash, Self::Spam];

    /// How a cursor names it.
    pub fn tag(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Trash => "trash",
            Self::Spam => "spam",
        }
    }

    pub fn tagged(tag: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|folder| folder.tag() == tag)
    }

    fn role(self) -> MailboxRole {
        match self {
            Self::All => MailboxRole::AllMail,
            Self::Trash => MailboxRole::Trash,
            Self::Spam => MailboxRole::Junk,
        }
    }

    /// Opens it, which is `mailbox`, afresh. All Mail holds the rest of the account: without it
    /// nothing is read.
    pub fn open<D: Dial>(self, link: &mut Link<D>, mailbox: &RemoteMailboxId) -> Result<Opening, ServerError> {
        match link.open(mailbox, Choose::Afresh) {
            Ok(Some(selected)) => Ok(Opening::Open(selected)),
            Ok(None) if self == Self::All => Err(self.unshown()),
            Ok(None) => Ok(Opening::Gone),
            // While Gmail still talks to Ore, it is this folder alone that it won't open.
            Err(ServerError::Refused(_) | ServerError::Unavailable(_)) if self != Self::All && link.is_connected() => {
                Ok(Opening::Closed)
            }
            Err(error) => Err(error),
        }
    }

    /// What Gmail not showing it over IMAP comes to.
    pub fn unshown(self) -> ServerError {
        let name = match self {
            Self::All => "All Mail",
            Self::Trash => "Trash",
            Self::Spam => "Spam",
        };
        ServerError::Refused(format!(
            "Gmail doesn’t show Ore {name}. In Gmail’s settings, under Labels, turn on “Show in IMAP” for {name}."
        ))
    }
}

/// What came of opening a [`Folder`].
pub(super) enum Opening {
    Open(Selected),
    /// Trash or Spam, no longer shown over IMAP.
    Gone,
    /// Trash or Spam, which Gmail won't open for now: what it holds can't be told.
    Closed,
}

/// How a change says a mailbox to Gmail.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Said {
    /// A label put on a message and taken off: Gmail's own (`\Inbox`) or the person's.
    Label(Vec<u8>),
    /// A folder a message is moved into, and out of: Trash or Spam.
    Folder(Folder),
    /// Nothing Ore can change: Gmail alone files messages in Sent and Drafts, and All Mail and
    /// Starred follow from the rest.
    Fixed,
}

/// The account's folders as Gmail last listed them.
#[derive(Debug)]
pub(super) struct Places {
    mailboxes: Vec<RemoteMailbox>,
    /// Labels found on messages that name no folder Gmail listed when asked again.
    hidden: HashSet<Vec<u8>>,
}

impl Places {
    /// The folders Gmail lists now. A server without Gmail's extension isn't Gmail's, and one that
    /// shows no All Mail can't be read: every message is read from there.
    pub fn list<D: Dial>(link: &mut Link<D>) -> Result<Self, ServerError> {
        if !link.offers("X-GM-EXT-1")? {
            return Err(ServerError::Refused("The server isn’t Gmail’s: it doesn’t speak Gmail’s IMAP.".to_owned()));
        }
        Self::of(link.run(|client| client.list())?)
    }

    /// The folders `listed`, as Gmail lists them.
    pub fn of(listed: Vec<ListItem>) -> Result<Self, ServerError> {
        let mailboxes = folders::marked(listed, &GMAIL_MARKS)?;
        if !mailboxes.iter().any(|mailbox| mailbox.role == MailboxRole::AllMail) {
            return Err(Folder::All.unshown());
        }
        Ok(Self { mailboxes, hidden: HashSet::new() })
    }

    /// The account's mailboxes.
    pub fn mailboxes(&self) -> &[RemoteMailbox] {
        &self.mailboxes
    }

    /// The labels Gmail shows, each by the folder it is.
    pub fn labels(&self) -> BTreeSet<RemoteMailboxId> {
        self.mailboxes.iter().map(|mailbox| mailbox.id.clone()).collect()
    }

    /// Lists the folders again where any of `labels` names none listed, once: those that still
    /// name none are hidden from IMAP, and passed over from then on.
    pub fn learn<'l, D: Dial>(
        &mut self,
        link: &mut Link<D>,
        labels: impl IntoIterator<Item = &'l Vec<u8>>,
    ) -> Result<(), ServerError> {
        let unknown: HashSet<&Vec<u8>> =
            labels.into_iter().filter(|label| !self.hidden.contains(*label) && self.is_unknown(label)).collect();
        if unknown.is_empty() {
            return Ok(());
        }
        let listed = Self::list(link)?;
        let mut hidden = std::mem::take(&mut self.hidden);
        hidden.extend(unknown.into_iter().filter(|label| listed.is_unknown(label)).cloned());
        *self = Self { hidden, ..listed };
        Ok(())
    }

    /// Each folder messages are read from that Gmail shows, in the order they are read, with its
    /// mailbox.
    pub fn folders(&self) -> Vec<(Folder, RemoteMailboxId)> {
        Folder::ALL.into_iter().filter_map(|folder| Some((folder, self.of_folder(folder)?.clone()))).collect()
    }

    /// The mailbox of `folder`, when Gmail shows it.
    pub fn of_folder(&self, folder: Folder) -> Option<&RemoteMailboxId> {
        self.with_role(folder.role())
    }

    /// The folder messages are read from that `mailbox` is, when it is one.
    pub fn folder(&self, mailbox: &RemoteMailboxId) -> Option<Folder> {
        Folder::ALL.into_iter().find(|&folder| self.of_folder(folder) == Some(mailbox))
    }

    /// The Inbox.
    pub fn inbox(&self) -> Option<&RemoteMailboxId> {
        self.with_role(MailboxRole::Inbox)
    }

    /// The mailboxes a message read from `folder` with `labels` is filed in: the folder itself
    /// for Trash and Spam, and each mailbox a label names. Those whose contents follow from the
    /// rest (All Mail, Starred) are left out.
    pub fn filed(&self, folder: Folder, labels: &[Vec<u8>]) -> Vec<RemoteMailboxId> {
        let own = (folder != Folder::All).then(|| self.of_folder(folder)).flatten();
        let mut filed: Vec<RemoteMailboxId> = Vec::new();
        for mailbox in own.into_iter().chain(labels.iter().filter_map(|label| self.labelled(label))) {
            if !filed.contains(mailbox) {
                filed.push(mailbox.clone());
            }
        }
        filed
    }

    /// How a change says `mailbox` to Gmail; none for a mailbox Gmail doesn't list.
    pub fn said(&self, mailbox: &RemoteMailboxId) -> Option<Said> {
        let role = self.mailboxes.iter().find(|listed| listed.id == *mailbox)?.role;
        Some(match role {
            MailboxRole::Inbox => Said::Label(b"\\Inbox".to_vec()),
            MailboxRole::Important => Said::Label(b"\\Important".to_vec()),
            MailboxRole::Custom => Said::Label(mailbox.as_str().as_bytes().to_vec()),
            MailboxRole::Trash => Said::Folder(Folder::Trash),
            MailboxRole::Junk => Said::Folder(Folder::Spam),
            MailboxRole::Sent
            | MailboxRole::Drafts
            | MailboxRole::Archive
            | MailboxRole::AllMail
            | MailboxRole::Flagged => Said::Fixed,
        })
    }

    /// The label a search for `mailbox` looks under, when it is one All Mail holds: Gmail's own
    /// as it writes them, the person's as their folders are named.
    pub fn searched_label(&self, mailbox: &RemoteMailboxId) -> Option<Vec<u8>> {
        let role = self.mailboxes.iter().find(|listed| listed.id == *mailbox)?.role;
        let own = |label: &str| Some(label.as_bytes().to_vec());
        match role {
            MailboxRole::Inbox => own("\\Inbox"),
            MailboxRole::Important => own("\\Important"),
            MailboxRole::Sent => own("\\Sent"),
            MailboxRole::Drafts => own("\\Draft"),
            MailboxRole::Flagged => own("\\Starred"),
            MailboxRole::Custom => Some(mailbox.as_str().as_bytes().to_vec()),
            MailboxRole::Archive | MailboxRole::AllMail | MailboxRole::Trash | MailboxRole::Junk => None,
        }
    }

    /// The mailbox `label` files a message in, when it is one Ore files by.
    fn labelled(&self, label: &[u8]) -> Option<&RemoteMailboxId> {
        match gmails_own(label) {
            Some(role) => self.with_role(role?),
            None => self.custom(label),
        }
    }

    /// Whether `label` names no folder Gmail listed: one of the person's, as Gmail's own are known.
    fn is_unknown(&self, label: &[u8]) -> bool {
        gmails_own(label).is_none() && self.custom(label).is_none()
    }

    fn custom(&self, label: &[u8]) -> Option<&RemoteMailboxId> {
        self.mailboxes
            .iter()
            .find(|mailbox| mailbox.role == MailboxRole::Custom && mailbox.id.as_str().as_bytes() == label)
            .map(|mailbox| &mailbox.id)
    }

    fn with_role(&self, role: MailboxRole) -> Option<&RemoteMailboxId> {
        self.mailboxes.iter().find(|mailbox| mailbox.role == role).map(|mailbox| &mailbox.id)
    }
}

/// Of Gmail's own labels, the role of the mailbox `label` files a message in: `Some(None)` for
/// one of Gmail's that files it nowhere Ore reads by label, none for the person's.
fn gmails_own(label: &[u8]) -> Option<Option<MailboxRole>> {
    if label.first() != Some(&b'\\') {
        return None;
    }
    let known = GMAILS_OWN.iter().find(|(own, _)| own.as_bytes().eq_ignore_ascii_case(label));
    Some(known.and_then(|&(_, role)| role))
}

#[cfg(test)]
mod tests;
