//! The account's mailboxes as an IMAP server lists them, in the store's terms: what each is for,
//! and where it sits. A mailbox's role comes from what the server says of it (SPECIAL-USE,
//! RFC 6154); a server that says nothing has its usual names read instead, as the first mail
//! programs to use them named them. An account may have more than one of a role's names, as other
//! mail programs leave a "Sent" of their own beside iCloud's "Sent Messages": iCloud's names come
//! first on iCloud, the commonest elsewhere.

use std::io::{Read, Write};

use ore_core::{Discarded, MailboxRole, RemoteMailbox, RemoteMailboxId, ServerError};
use ore_imap::{Client, ListItem, decode_name};

/// Whose names the mailboxes of a server that marks no special use go by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Naming {
    /// iCloud's.
    Icloud,
    /// Any other server's.
    Usual,
}

impl Naming {
    /// Those of the server `client` speaks to: iCloud's is known by an extension of its own.
    pub fn of<S: Read + Write>(client: &Client<S>) -> Self {
        if client.offers("XAPPLELITERAL") { Self::Icloud } else { Self::Usual }
    }

    /// The names `role`'s mailbox may have, the likeliest first, any case.
    fn names(self, role: MailboxRole) -> impl Iterator<Item = &'static str> {
        let icloud: &[(MailboxRole, &[&str])] = if self == Self::Icloud { &ICLOUD_NAMES } else { &[] };
        let of_role = move |(named, _): &&(MailboxRole, &[&str])| *named == role;
        icloud.iter().filter(of_role).chain(USUAL_NAMES.iter().filter(of_role)).flat_map(|(_, names)| *names).copied()
    }
}

/// The names iCloud's own mailboxes have where they aren't the commonest.
const ICLOUD_NAMES: [(MailboxRole, &[&str]); 2] =
    [(MailboxRole::Sent, &["Sent Messages"]), (MailboxRole::Trash, &["Deleted Messages"])];

/// The names a server gives each role's mailbox, the commonest first.
const USUAL_NAMES: [(MailboxRole, &[&str]); 5] = [
    (MailboxRole::Sent, &["Sent", "Sent Messages", "Sent Items", "Sent Mail"]),
    (MailboxRole::Drafts, &["Drafts", "Draft"]),
    (MailboxRole::Archive, &["Archive", "Archives"]),
    (MailboxRole::Junk, &["Junk", "Spam", "Junk E-mail", "Junk Email", "Bulk Mail", "Bulk"]),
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
/// the one of the likeliest name by `naming`. One that can't hold mail (`\Noselect`), or whose name
/// isn't text, is left out, and so is one listed again. A list without the Inbox is garbled: every
/// account has one.
pub(super) fn mailboxes(items: Vec<ListItem>, naming: Naming) -> Result<Vec<RemoteMailbox>, ServerError> {
    let listed = Listed::each(items);
    let mut roles = marked_roles(&listed, &MARKS);
    for (role, _) in USUAL_NAMES {
        if roles.contains(&role) {
            continue;
        }
        let called = |name: &str| {
            listed.iter().zip(&roles).position(|(mailbox, &marked)| {
                marked == MailboxRole::Custom && mailbox.path.len() == 1 && mailbox.named(name)
            })
        };
        if let Some(index) = naming.names(role).find_map(called) {
            roles[index] = role;
        }
    }
    remote(listed, roles)
}

/// Whether `listed` has a mailbox for each use every account is to have one for ([`missing`]).
pub(super) fn has_each(listed: &[RemoteMailbox]) -> bool {
    USUAL_NAMES.iter().all(|(role, _)| listed.iter().any(|mailbox| mailbox.role == *role))
}

/// The mailboxes every account is to have that `listed`, the server's own, has none for: where mail
/// sent, thrown away, archived and drafted goes. A server new to an account often has its Inbox
/// alone, and leaves the rest for the first mail program that needs them to make. Each is named the
/// likeliest name by `naming` that no other has, under `prefix`, where the account's own mailboxes
/// start.
pub(super) fn missing(listed: &[RemoteMailbox], naming: Naming, prefix: &str) -> Vec<RemoteMailbox> {
    let yet_to_be = |(role, _): &(MailboxRole, &[&str])| {
        if listed.iter().any(|mailbox| mailbox.role == *role) {
            return None;
        }
        let id = |name: &&str| format!("{prefix}{name}");
        let is_free = |name: &&str| !listed.iter().any(|mailbox| mailbox.id.as_str().eq_ignore_ascii_case(&id(name)));
        let name = naming.names(*role).find(is_free)?;
        Some(RemoteMailbox::new(RemoteMailboxId::new(id(&name)), *role, name))
    };
    USUAL_NAMES.iter().filter_map(yet_to_be).collect()
}

/// The mailboxes `items` lists, as [`mailboxes`] reads them, each one's role read from the
/// `marks` it carries alone: a server that marks every mailbox it has a use for, whose others are
/// the person's whatever their names.
pub(super) fn marked(items: Vec<ListItem>, marks: &[(&str, MailboxRole)]) -> Result<Vec<RemoteMailbox>, ServerError> {
    let listed = Listed::each(items);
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
    let discarded = |(mailbox, role): (&Listed, &MailboxRole)| Some((mailbox.path.clone(), role.discarded()?));
    let discarded: Vec<(Vec<String>, Discarded)> = listed.iter().zip(&roles).filter_map(discarded).collect();
    let within = |path: &[String]| {
        let lies_in = |(above, _): &&(Vec<String>, Discarded)| path.len() > above.len() && path.starts_with(above);
        discarded.iter().find(lies_in).map(|&(_, place)| place)
    };
    let remote = |(mailbox, role): (Listed, MailboxRole)| {
        let within = within(&mailbox.path);
        mailbox.remote(role).lying_in(within)
    };
    Ok(listed.into_iter().zip(roles).map(remote).collect())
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
    /// Those of `items` that can hold mail, each once however often it is listed: the Inbox in whatever case.
    fn each(items: Vec<ListItem>) -> Vec<Self> {
        let mut each: Vec<Self> = Vec::with_capacity(items.len());
        for mailbox in items.into_iter().filter_map(Self::of) {
            if !each.iter().any(|listed| listed.id == mailbox.id || listed.inbox && mailbox.inbox) {
                each.push(mailbox);
            }
        }
        each
    }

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
        // What some servers list for the root of all others.
        if path.iter().all(String::is_empty) {
            return None;
        }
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
