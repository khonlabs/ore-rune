//! The account's mailboxes as an IMAP server lists them, in the store's terms: what each is for,
//! and where it sits. A mailbox's role comes from what the server says of it (SPECIAL-USE,
//! RFC 6154); a server that says nothing has its usual names read instead, as the first mail
//! programs to use them named them.

use ore_core::{MailboxRole, RemoteMailbox, RemoteMailboxId, ServerError};
use ore_imap::{ListItem, decode_name};

/// The names a server that marks no special use gives each role's mailbox, any case.
const USUAL_NAMES: [(MailboxRole, &[&str]); 5] = [
    (MailboxRole::Sent, &["Sent", "Sent Messages", "Sent Items", "Sent Mail"]),
    (MailboxRole::Drafts, &["Drafts", "Draft"]),
    (MailboxRole::Archive, &["Archive", "Archives"]),
    (MailboxRole::Junk, &["Junk", "Spam", "Junk E-mail", "Junk Email", "Bulk Mail"]),
    (MailboxRole::Trash, &["Trash", "Deleted Messages", "Deleted Items", "Bin"]),
];

/// The special uses a server marks mailboxes with (RFC 6154), and the role each gives.
pub(super) const MARKS: [(&str, MailboxRole); 7] = [
    ("\\Sent", MailboxRole::Sent),
    ("\\Drafts", MailboxRole::Drafts),
    ("\\Archive", MailboxRole::Archive),
    ("\\Junk", MailboxRole::Junk),
    ("\\Trash", MailboxRole::Trash),
    ("\\All", MailboxRole::AllMail),
    ("\\Flagged", MailboxRole::Flagged),
];

/// The mailboxes `items` lists, each role given to one at most: the first the server marks, else
/// the first by its usual name. One that can't hold mail (`\Noselect`), or whose name isn't text,
/// is left out. A list without the Inbox is garbled: every account has one.
pub(super) fn mailboxes(items: Vec<ListItem>) -> Result<Vec<RemoteMailbox>, ServerError> {
    let listed: Vec<Listed> = items.into_iter().filter_map(Listed::of).collect();
    let mut roles = marked_roles(&listed, &MARKS);
    for (role, names) in USUAL_NAMES {
        if roles.contains(&role) {
            continue;
        }
        let usual = listed.iter().zip(&roles).position(|(mailbox, &marked)| {
            marked == MailboxRole::Custom && mailbox.path.len() == 1 && names.iter().any(|name| mailbox.named(name))
        });
        if let Some(index) = usual {
            roles[index] = role;
        }
    }
    remote(listed, roles)
}

/// The mailboxes `items` lists, as [`mailboxes`] reads them, each one's role read from the
/// `marks` it carries alone: a server that marks every mailbox it has a use for, whose others are
/// the person's whatever their names.
pub(super) fn marked(items: Vec<ListItem>, marks: &[(&str, MailboxRole)]) -> Result<Vec<RemoteMailbox>, ServerError> {
    let listed: Vec<Listed> = items.into_iter().filter_map(Listed::of).collect();
    let roles = marked_roles(&listed, marks);
    remote(listed, roles)
}

/// The role each of `listed` is marked with among `marks`, each role given to the first marked
/// with it alone.
fn marked_roles(listed: &[Listed], marks: &[(&str, MailboxRole)]) -> Vec<MailboxRole> {
    let mut roles: Vec<MailboxRole> = Vec::with_capacity(listed.len());
    for mailbox in listed {
        let role = mailbox.marked_role(marks);
        roles.push(if role != MailboxRole::Custom && roles.contains(&role) { MailboxRole::Custom } else { role });
    }
    roles
}

/// `listed` in the store's terms, each with its role. A list without the Inbox is garbled.
fn remote(listed: Vec<Listed>, roles: Vec<MailboxRole>) -> Result<Vec<RemoteMailbox>, ServerError> {
    if !roles.contains(&MailboxRole::Inbox) {
        return Err(ServerError::Garbled("The server listed no Inbox.".to_owned()));
    }
    Ok(listed.into_iter().zip(roles).map(|(mailbox, role)| mailbox.remote(role)).collect())
}

/// A mailbox the server listed that can hold mail.
struct Listed {
    id: RemoteMailboxId,
    attributes: Vec<String>,
    inbox: bool,
    /// Its levels, decoded, the Inbox left out of a folder's under it (`INBOX.Receipts`).
    path: Vec<String>,
}

impl Listed {
    fn of(item: ListItem) -> Option<Self> {
        let unselectable = ["\\Noselect", "\\NonExistent"];
        if item.attributes.iter().any(|attribute| unselectable.iter().any(|no| attribute.eq_ignore_ascii_case(no))) {
            return None;
        }
        let decoded = decode_name(&item.name);
        let id = RemoteMailboxId::new(String::from_utf8(item.name).ok()?);
        // The Inbox is named so in any case, and no other mailbox is.
        let inbox = id.as_str().eq_ignore_ascii_case("INBOX");
        let mut path: Vec<String> = match item.delimiter {
            Some(delimiter) => decoded.split(delimiter).filter(|level| !level.is_empty()).map(str::to_owned).collect(),
            None => vec![decoded],
        };
        if path.len() > 1 && path[0].eq_ignore_ascii_case("INBOX") {
            path.remove(0);
        }
        Some(Self { id, attributes: item.attributes, inbox, path })
    }

    /// The role the server marks it with among `marks`, or the Inbox's.
    fn marked_role(&self, marks: &[(&str, MailboxRole)]) -> MailboxRole {
        if self.inbox {
            return MailboxRole::Inbox;
        }
        marks
            .iter()
            .find(|(mark, _)| self.attributes.iter().any(|attribute| attribute.eq_ignore_ascii_case(mark)))
            .map_or(MailboxRole::Custom, |&(_, role)| role)
    }

    fn named(&self, name: &str) -> bool {
        self.path.last().is_some_and(|last| last.eq_ignore_ascii_case(name))
    }

    fn remote(self, role: MailboxRole) -> RemoteMailbox {
        match role {
            MailboxRole::Custom => RemoteMailbox::nested(self.id, self.path),
            role => {
                let name = self.path.last().cloned().unwrap_or_default();
                RemoteMailbox::new(self.id, role, name)
            }
        }
    }
}

#[cfg(test)]
mod tests;
