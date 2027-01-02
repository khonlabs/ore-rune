//! Gmail's labels in the store's terms. Gmail files a message under any number of labels: its own
//! places (the Inbox, Important, Sent, Drafts, Spam, Trash) and the person's labels, nested by `/`
//! in their names. Each is a mailbox of the account, by the label's id.
//!
//! Other labels are marks, not places. Unread and Starred are a message's flags; Starred is also
//! the account's Flagged, which follows the flag. Gmail's categories (the Inbox's tabs) are read
//! apart ([`categories`](super::categories)); its other marks (superstars) are left out. What
//! carries its label for chats is a message of Google's old chat, and no mail: Ore passes it over
//! wherever Gmail lists it. Gmail has no label for All Mail, every message outside Spam and Trash:
//! its mailbox is made here, by an id no label has, and never named to Gmail.
//!
//! The labels come and go while Ore reads the mail that carries them, so each read is made against
//! the labels Gmail lists by then ([`Labels`]).

use std::collections::{HashMap, HashSet};

use ore_core::{Change, Flags, MailboxRole, Refile, RemoteMailbox, RemoteMailboxId, ServerError};
use serde::Deserialize;

use super::api::{Api, cost};

pub(super) const INBOX: &str = "INBOX";
pub(super) const SENT: &str = "SENT";
pub(super) const DRAFT: &str = "DRAFT";
pub(super) const SPAM: &str = "SPAM";
pub(super) const TRASH: &str = "TRASH";
pub(super) const UNREAD: &str = "UNREAD";
pub(super) const STARRED: &str = "STARRED";
pub(super) const CHAT: &str = "CHAT";

/// All Mail's id: Ore's own, since Gmail has no label for it.
pub(super) const ALL_MAIL: &str = "ore:all-mail";

/// Gmail's labels for its places, and what each is for.
const PLACES: [(&str, MailboxRole); 6] = [
    (INBOX, MailboxRole::Inbox),
    ("IMPORTANT", MailboxRole::Important),
    (SENT, MailboxRole::Sent),
    (DRAFT, MailboxRole::Drafts),
    (SPAM, MailboxRole::Junk),
    (TRASH, MailboxRole::Trash),
];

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

/// The account's labels, as Gmail listed them last: asked for when first needed, and again when
/// mail names one never heard of, made since the list was.
pub(super) struct Labels {
    api: Api,
    listing: Option<Listing>,
    /// Every label Gmail was asked for: those it listed ever, and those mail named. One the last
    /// listing lacks is gone, and isn't asked for again.
    heard: HashSet<String>,
}

/// The labels Gmail listed, and which of them are places.
struct Listing {
    labels: Vec<Label>,
    places: Places,
}

impl Labels {
    pub fn new(api: Api) -> Self {
        Self { api, listing: None, heard: HashSet::new() }
    }

    /// The labels Gmail listed last.
    pub fn listed(&mut self) -> Result<&[Label], ServerError> {
        Ok(&self.listing()?.labels)
    }

    /// The labels Gmail lists now.
    pub fn list(&mut self) -> Result<&[Label], ServerError> {
        Ok(&self.list_anew()?.labels)
    }

    /// Which labels file a message, for mail that names each of `named`: listed again first when
    /// one was never heard of. One Gmail doesn't list even so is gone, and files nothing. One it
    /// does may be new to the store, which then has the mailboxes listed again.
    pub fn placing<'a>(&mut self, named: impl IntoIterator<Item = &'a String>) -> Result<&Places, ServerError> {
        self.listing()?;
        let unheard: Vec<String> = named.into_iter().filter(|label| !self.heard.contains(*label)).cloned().collect();
        if !unheard.is_empty() {
            self.list_anew()?;
            self.heard.extend(unheard);
        }
        Ok(&self.listing()?.places)
    }

    fn listing(&mut self) -> Result<&Listing, ServerError> {
        match self.listing.take() {
            Some(listing) => Ok(self.listing.insert(listing)),
            None => self.list_anew(),
        }
    }

    fn list_anew(&mut self) -> Result<&Listing, ServerError> {
        #[derive(Deserialize)]
        struct Listed {
            #[serde(default)]
            labels: Vec<Label>,
        }
        let Listed { labels } = self
            .api
            .get("/labels", cost::LABELS)?
            .ok_or_else(|| ServerError::Garbled("Gmail has no labels.".to_owned()))?;
        self.heard.extend(labels.iter().map(|label| label.id.clone()));
        Ok(self.listing.insert(Listing { places: Places::of(&labels), labels }))
    }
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

/// Which labels on a message are places it is filed in: of those Gmail lists, its own places and the
/// person's labels. The rest are marks (superstars and the like).
#[derive(Debug, Default)]
pub(super) struct Places {
    /// Each place's mailbox by its label, its name held once however many messages are filed in it.
    filing: HashMap<String, RemoteMailboxId>,
}

impl Places {
    pub fn of(labels: &[Label]) -> Self {
        Self { filing: filing(labels).map(|label| (label.to_owned(), RemoteMailboxId::new(label))).collect() }
    }

    /// The mailboxes `labels` file a message in.
    pub fn filed(&self, labels: &[impl AsRef<str>]) -> Vec<RemoteMailboxId> {
        labels.iter().filter_map(|label| self.filing.get(label.as_ref())).cloned().collect()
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

/// The flags Gmail keeps as labels, and whether carrying the label sets the flag or clears it: a
/// message is read unless Unread, flagged when Starred, a draft in Drafts. Gmail keeps no mark of a
/// message answered or forwarded.
const FLAGS: [(Flags, &str, bool); 3] =
    [(Flags::SEEN, UNREAD, false), (Flags::FLAGGED, STARRED, true), (Flags::DRAFT, DRAFT, true)];

/// The labels that are flags.
pub(super) fn flagging() -> impl Iterator<Item = &'static str> {
    FLAGS.iter().map(|(_, label, _)| *label)
}

/// The flags `labels`, all that a message carries, give it.
pub(super) fn flags(labels: &[impl AsRef<str>]) -> Flags {
    FLAGS.iter().fold(Flags::empty(), |flags, &(flag, label, sets)| flags.with(flag, carried(labels, label) == sets))
}

/// What a message changes by, `on` having been put on it and `off` taken off, whatever else it
/// carries: its flags, and where it is filed among `places`.
pub(super) fn change(on: &[String], off: &[String], places: &Places) -> Change<RemoteMailboxId> {
    let (mut set, mut clear) = (Flags::empty(), Flags::empty());
    for (flag, label, sets) in FLAGS {
        let (when_on, when_off) = if sets { (&mut set, &mut clear) } else { (&mut clear, &mut set) };
        *when_on = when_on.with(flag, carried(on, label));
        *when_off = when_off.with(flag, carried(off, label));
    }
    let (add, remove) = (places.filed(on), places.filed(off));
    let refile = (!add.is_empty() || !remove.is_empty()).then_some(Refile::Labels { add, remove });
    Change { set, clear, refile }
}

/// What leaves a message flagged as `flags`, all that Gmail says of it, and marked as it was in
/// what Gmail doesn't keep.
pub(super) fn flagged(flags: Flags) -> Change<RemoteMailboxId> {
    let kept = FLAGS.iter().fold(Flags::empty(), |kept, &(flag, ..)| kept.union(flag));
    Change { set: flags.intersection(kept), clear: kept.difference(flags), refile: None }
}

/// The labels that set the flags `set` and clear those `clear` mean to Gmail: to put on, and to
/// take off. Flags Gmail keeps no mark of are left out.
pub(super) fn flag_labels(set: Flags, clear: Flags) -> (Vec<&'static str>, Vec<&'static str>) {
    let labels = |set: Flags, clear: Flags| {
        let put = FLAGS.into_iter().filter(move |&(flag, _, sets)| if sets { set } else { clear }.contains(flag));
        put.map(|(_, label, _)| label).collect()
    };
    (labels(set, clear), labels(clear, set))
}

fn carried(labels: &[impl AsRef<str>], label: &str) -> bool {
    labels.iter().any(|on| on.as_ref() == label)
}

#[cfg(test)]
mod tests;
