//! Gmail's labels in the store's terms. Gmail files a message under any number of labels: its own
//! places (the Inbox, Important, Sent, Drafts, Spam, Trash) and the person's labels, nested by `/`
//! in their names. Each is a mailbox of the account, by the label's id.
//!
//! Other labels are marks, not places. Unread and Starred are a message's flags; Starred is also
//! the account's Flagged, which follows the flag. Gmail's categories (the Inbox's tabs) are a
//! message's category as it comes in; chats and its other marks (superstars) are left out. Gmail
//! has no label for All Mail, every message
//! outside Spam and Trash: its mailbox is made here, by an id no label has, and never named to
//! Gmail.

use std::collections::HashSet;

use ore_core::{Category, Flags, MailboxRole, RemoteMailbox, RemoteMailboxId, ServerError};
use serde::Deserialize;

use super::api::{Api, cost};

pub(super) const INBOX: &str = "INBOX";
pub(super) const SENT: &str = "SENT";
pub(super) const DRAFT: &str = "DRAFT";
pub(super) const SPAM: &str = "SPAM";
pub(super) const TRASH: &str = "TRASH";
pub(super) const UNREAD: &str = "UNREAD";
pub(super) const STARRED: &str = "STARRED";

/// All Mail's id: Ore's own, since Gmail has no label for it.
pub(super) const ALL_MAIL: &str = "ore:all-mail";

/// Gmail's labels for its categories, the tabs of its Inbox.
const CATEGORIES: [(&str, Category); 5] = [
    ("CATEGORY_PERSONAL", Category::Primary),
    ("CATEGORY_PROMOTIONS", Category::Promotions),
    ("CATEGORY_SOCIAL", Category::Social),
    ("CATEGORY_UPDATES", Category::Updates),
    ("CATEGORY_FORUMS", Category::Forums),
];

/// Gmail's labels for its places, and what each is for.
const PLACES: [(&str, MailboxRole); 6] = [
    (INBOX, MailboxRole::Inbox),
    ("IMPORTANT", MailboxRole::Important),
    (SENT, MailboxRole::Sent),
    (DRAFT, MailboxRole::Drafts),
    (SPAM, MailboxRole::Junk),
    (TRASH, MailboxRole::Trash),
];

/// The labels Gmail lists (`labels.list`).
#[derive(Debug, Default, Deserialize)]
pub(super) struct Labels {
    #[serde(default)]
    pub labels: Vec<Label>,
}

/// A label as Gmail lists it: `system` for Gmail's own, `user` for one the person made.
#[derive(Clone, Debug, Deserialize)]
pub(super) struct Label {
    pub id: String,
    pub name: String,
    #[serde(rename = "type", default)]
    pub kind: String,
}

impl Label {
    fn is_the_persons(&self) -> bool {
        self.kind == "user"
    }
}

/// The labels Gmail lists for the account now.
pub(super) fn list(api: &Api) -> Result<Vec<Label>, ServerError> {
    let listed: Labels =
        api.get("/labels", cost::LABELS)?.ok_or_else(|| ServerError::Garbled("Gmail has no labels.".to_owned()))?;
    Ok(listed.labels)
}

/// The account's mailboxes, from the labels Gmail lists: its places, Flagged, the person's labels
/// and All Mail. A list without the Inbox is garbled: every account has one.
pub(super) fn mailboxes(labels: &[Label]) -> Result<Vec<RemoteMailbox>, ServerError> {
    if !labels.iter().any(|label| label.id == INBOX) {
        return Err(ServerError::Garbled("Gmail listed no Inbox.".to_owned()));
    }
    let mut mailboxes: Vec<RemoteMailbox> = labels
        .iter()
        .filter_map(|label| {
            let id = RemoteMailboxId::new(label.id.as_str());
            if let Some(role) = place(&label.id) {
                Some(RemoteMailbox::new(id, role, label.name.as_str()))
            } else if label.id == STARRED {
                Some(RemoteMailbox::new(id, MailboxRole::Flagged, label.name.as_str()))
            } else if label.is_the_persons() {
                let path: Vec<String> =
                    label.name.split('/').filter(|level| !level.is_empty()).map(str::to_owned).collect();
                Some(RemoteMailbox::nested(id, if path.is_empty() { vec![label.name.clone()] } else { path }))
            } else {
                None
            }
        })
        .collect();
    mailboxes.push(RemoteMailbox::new(RemoteMailboxId::new(ALL_MAIL), MailboxRole::AllMail, "All Mail"));
    Ok(mailboxes)
}

/// Which labels on a message are places it is filed in: every label but the marks. Gmail's own
/// marks are known by the labels it lists, and those of every account by their ids, so a label
/// unknown when the labels were read is taken for a place: the store, not knowing it either, has
/// the mailboxes listed again, and the marks read again with them.
#[derive(Debug, Default)]
pub(super) struct Places {
    /// Gmail's labels that are neither places nor flags (superstars and the like).
    marks: HashSet<String>,
}

impl Places {
    pub fn of(labels: &[Label]) -> Self {
        let marks = labels
            .iter()
            .filter(|label| !label.is_the_persons() && place(&label.id).is_none())
            .map(|label| label.id.clone())
            .collect();
        Self { marks }
    }

    /// The mailboxes `labels` file a message in.
    pub fn filed(&self, labels: &[String]) -> Vec<RemoteMailboxId> {
        labels.iter().filter(|label| self.is_place(label)).map(|label| RemoteMailboxId::new(label.as_str())).collect()
    }

    fn is_place(&self, label: &str) -> bool {
        let mark = matches!(label, UNREAD | STARRED | "CHAT") || label.starts_with("CATEGORY_");
        !mark && !self.marks.contains(label)
    }
}

/// Of the labels Gmail lists, those that file a message in a mailbox: Gmail's places and the
/// person's labels.
pub(super) fn filing(labels: &[Label]) -> impl Iterator<Item = &str> {
    labels.iter().filter(|label| label.is_the_persons() || place(&label.id).is_some()).map(|label| label.id.as_str())
}

/// Whether Ore may put `label` on a message or take it off: Gmail alone files messages in Sent and
/// Drafts, and refuses a request that names them; All Mail is no label at all.
pub(super) fn is_settable(label: &str) -> bool {
    !matches!(label, SENT | DRAFT | ALL_MAIL)
}

/// The role of Gmail's place `label`, when it is one.
fn place(label: &str) -> Option<MailboxRole> {
    PLACES.iter().find(|(id, _)| *id == label).map(|&(_, role)| role)
}

/// The flags `labels` give a message: read unless Unread, flagged when Starred, a draft in Drafts.
/// Gmail keeps no mark of a message answered or forwarded.
pub(super) fn flags(labels: &[String]) -> Flags {
    let has = |label: &str| labels.iter().any(|on| on == label);
    Flags::empty().with(Flags::SEEN, !has(UNREAD)).with(Flags::FLAGGED, has(STARRED)).with(Flags::DRAFT, has(DRAFT))
}

/// The category Gmail sorted a message under `labels` into, if it did.
pub(super) fn category(labels: &[String]) -> Option<Category> {
    CATEGORIES.iter().find(|(id, _)| labels.iter().any(|label| label == id)).map(|&(_, category)| category)
}

/// The labels that set the flags `set` and clear those `clear` mean to Gmail: to put on, and to
/// take off. Flags Gmail keeps no mark of are left out.
pub(super) fn flag_labels(set: Flags, clear: Flags) -> (Vec<&'static str>, Vec<&'static str>) {
    let (mut add, mut remove) = (Vec::new(), Vec::new());
    for (flag, label, set_adds) in [(Flags::SEEN, UNREAD, false), (Flags::FLAGGED, STARRED, true)] {
        if set.contains(flag) {
            if set_adds { add.push(label) } else { remove.push(label) }
        }
        if clear.contains(flag) {
            if set_adds { remove.push(label) } else { add.push(label) }
        }
    }
    (add, remove)
}

#[cfg(test)]
mod tests;
