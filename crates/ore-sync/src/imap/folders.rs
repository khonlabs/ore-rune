//! The account's mailboxes as an IMAP server lists them, in the store's terms: what each is for,
//! and where it sits. A mailbox's role comes from what the server says of it (SPECIAL-USE,
//! RFC 6154); a server that says nothing has its usual names read instead, as the first mail
//! programs to use them named them.

use ore_core::{MailboxRole, RemoteMailbox, RemoteMailboxId, ServerError, SyncScope};
use ore_imap::{ListItem, decode_name};

/// The names a server that marks no special use gives each role's mailbox, any case.
const USUAL_NAMES: [(MailboxRole, &[&str]); 5] = [
    (MailboxRole::Sent, &["Sent", "Sent Messages", "Sent Items", "Sent Mail"]),
    (MailboxRole::Drafts, &["Drafts", "Draft"]),
    (MailboxRole::Archive, &["Archive", "Archives"]),
    (MailboxRole::Junk, &["Junk", "Spam", "Junk E-mail", "Junk Email", "Bulk Mail"]),
    (MailboxRole::Trash, &["Trash", "Deleted Messages", "Deleted Items", "Bin"]),
];

/// The order a server's mailboxes are read in: what the person looks at first, first.
const READ_ORDER: [MailboxRole; 7] = [
    MailboxRole::Inbox,
    MailboxRole::Sent,
    MailboxRole::Drafts,
    MailboxRole::Archive,
    MailboxRole::Custom,
    MailboxRole::Junk,
    MailboxRole::Trash,
];

/// The mailboxes `items` lists, each role given to one at most: the first the server marks, else
/// the first by its usual name. One that can't hold mail (`\Noselect`), or whose name isn't text,
/// is left out. A list without the Inbox is garbled: every account has one.
pub(super) fn mailboxes(items: Vec<ListItem>) -> Result<Vec<RemoteMailbox>, ServerError> {
    let listed: Vec<Listed> = items.into_iter().filter_map(Listed::of).collect();
    let mut roles: Vec<MailboxRole> = listed.iter().map(Listed::marked_role).collect();
    let mut taken: Vec<MailboxRole> = Vec::new();
    for role in &mut roles {
        if *role != MailboxRole::Custom && taken.contains(role) {
            *role = MailboxRole::Custom;
        }
        taken.push(*role);
    }
    for (role, names) in USUAL_NAMES {
        if taken.contains(&role) {
            continue;
        }
        let usual = listed.iter().zip(&roles).position(|(mailbox, &marked)| {
            marked == MailboxRole::Custom && mailbox.path.len() == 1 && names.iter().any(|name| mailbox.named(name))
        });
        if let Some(index) = usual {
            roles[index] = role;
        }
    }
    if !roles.contains(&MailboxRole::Inbox) {
        return Err(ServerError::Garbled("The server listed no Inbox.".to_owned()));
    }
    Ok(listed.into_iter().zip(roles).map(|(mailbox, role)| mailbox.remote(role)).collect())
}

/// The scopes `mailboxes` are read by, in [`READ_ORDER`]: one each, but for those whose contents
/// follow from the rest (All Mail, Flagged), which hold copies of what the others hold.
pub(super) fn scopes(mailboxes: &[RemoteMailbox]) -> Vec<SyncScope> {
    READ_ORDER
        .iter()
        .flat_map(|&role| mailboxes.iter().filter(move |mailbox| mailbox.role == role))
        .map(|mailbox| SyncScope::Mailbox(mailbox.id.clone()))
        .collect()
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

    /// The role the server marks it with, or the Inbox's.
    fn marked_role(&self) -> MailboxRole {
        if self.inbox {
            return MailboxRole::Inbox;
        }
        let marks = [
            ("\\Sent", MailboxRole::Sent),
            ("\\Drafts", MailboxRole::Drafts),
            ("\\Archive", MailboxRole::Archive),
            ("\\Junk", MailboxRole::Junk),
            ("\\Trash", MailboxRole::Trash),
            ("\\All", MailboxRole::AllMail),
            ("\\Flagged", MailboxRole::Flagged),
        ];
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
