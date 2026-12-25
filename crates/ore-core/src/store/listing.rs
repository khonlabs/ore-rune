//! The mailboxes each account's server lists. A listing is taken as the account's mailboxes now:
//! a mailbox keeps its place in Ore under the server's name for it, however it is renamed, recast or
//! thrown away, one listed for the first time is made, and one no longer listed goes. One Ore offered
//! before its server made it is the same once it is made ([`RemoteMailbox::formerly`]).
//!
//! Synced mail goes with a folder gone (the server took it along) and loses a label gone. Where its name
//! outlives a move, it may have been moved out of a folder of mail kept before that went: it is filed
//! nowhere until its server says ([`MailStore::doubt_unfiled`]). Mail known here alone is never lost: it
//! moves to the mailbox that now plays the part the gone one played, or, in an account of folders where
//! none does, to the Inbox. So does what a change yet to be made files in a mailbox that takes mail no
//! more; where none plays its part, the message stays where it was. What becomes of a mailbox is said in
//! one place, its [`Fate`].

use std::sync::Arc;

use crate::{
    AccountId, MailStore, Mailbox, MailboxId, MailboxRole, MessageId, Organization, Placement, RemoteMailbox,
    RemoteMailboxId, Request, ServerCopy, Stage, StoreError, SyncScope,
};

use super::filing;
use super::index::Shelf;

/// What becomes of the mail filed in a mailbox, and of what is yet to be filed there, as the account's
/// server lists its mailboxes anew. Of a mailbox where neither changes, there is nothing to say.
struct Fate {
    mailbox: MailboxId,
    mail: Filed,
    /// Which mailbox a change yet to be made there is for from now on: the same, the one that plays its
    /// part now, or none, in which case it isn't made.
    takes: Option<MailboxId>,
}

/// What becomes of the mail its server filed in a mailbox.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Filed {
    /// It stays there.
    Stays,
    /// It is filed there no more: it carries what else it carried, or lies where its server says.
    Leaves,
    /// It went with the mailbox, unless it is filed elsewhere too.
    Goes,
}

impl Fate {
    /// What becomes of `mailbox`, the account having the mailboxes `after`; none where it takes mail as it
    /// did, under the name it had. `names_by_mailbox` says whether its server calls a message by the
    /// mailbox it is in.
    fn of(mailbox: &Mailbox, after: &[Mailbox], names_by_mailbox: bool) -> Option<Self> {
        let now = after.iter().find(|after| after.id == mailbox.id);
        let mail = match now {
            // What was filed among the mail thrown away was deleted with it.
            None if names_by_mailbox || mailbox.discarded().is_some() => Filed::Goes,
            None => Filed::Leaves,
            Some(now) if !now.role.is_derived() => Filed::Stays,
            Some(_) if names_by_mailbox => Filed::Goes,
            Some(_) => Filed::Leaves,
        };
        let is_called_as_before = now.is_some_and(|now| now.remote == mailbox.remote);
        let takes_no_more = now.is_none_or(|now| mailbox.takes_moved_mail() && !now.takes_moved_mail());
        if mail == Filed::Stays && is_called_as_before && !takes_no_more {
            return None;
        }
        let takes = if takes_no_more { successor(mailbox.role, after) } else { Some(mailbox.id) };
        Some(Self { mailbox: mailbox.id, mail, takes })
    }
}

/// Which of the mailboxes `after`, the first in the sidebar's order, now plays `role`, for what was in
/// one that does no more. None for a folder of the person's own: no other plays its part.
fn successor(role: MailboxRole, after: &[Mailbox]) -> Option<MailboxId> {
    let plays = |mailbox: &&Mailbox| role != MailboxRole::Custom && mailbox.role == role;
    after.iter().filter(plays).min_by_key(|mailbox| &mailbox.path).map(|mailbox| mailbox.id)
}

impl MailStore {
    /// Takes `listed` as `account`'s mailboxes, as its server now lists them. Refuses a list
    /// without an Inbox, or naming one mailbox twice: no server lists either. A list the same as
    /// the last changes nothing.
    pub fn replace_mailboxes(&mut self, account: AccountId, listed: Vec<RemoteMailbox>) -> Result<(), StoreError> {
        let organization = self.account(account).ok_or(StoreError::UnknownAccount(account))?.organization;
        if !listed.iter().any(|m| m.role == MailboxRole::Inbox) {
            return Err(StoreError::NoMailboxWithRole { account, role: MailboxRole::Inbox });
        }
        for (i, mailbox) in listed.iter().enumerate() {
            if listed[..i].iter().any(|m| m.id == mailbox.id) {
                return Err(StoreError::DuplicateRemoteMailbox { account, mailbox: mailbox.id.clone() });
            }
        }

        let before: Vec<Mailbox> = self.mailboxes_of(account).cloned().collect();
        let after: Vec<Mailbox> = listed.into_iter().map(|remote| self.adopt(account, &before, remote)).collect();
        if same_mailboxes(&before, &after) {
            return Ok(());
        }
        let names_by_mailbox = self.names_by_mailbox(account);
        let fates: Vec<Fate> = before.iter().filter_map(|was| Fate::of(was, &after, names_by_mailbox)).collect();
        let gone: Vec<MailboxId> =
            before.iter().map(|was| was.id).filter(|id| !after.iter().any(|now| now.id == *id)).collect();
        // One recast or thrown away has its mail counted otherwise.
        let is_as_before = |was: &Mailbox| {
            after.iter().any(|now| now.id == was.id && now.role == was.role && now.within == was.within)
        };
        let touched: Vec<MailboxId> = before.iter().filter(|was| !is_as_before(was)).map(|was| was.id).collect();
        let listed: Vec<RemoteMailboxId> = after.iter().filter_map(|m| m.remote.clone()).collect();

        // Each message filed in a mailbox gone or recast, or whose server is being asked to file it in or
        // out of one with a fate, leaves every list it shows in while the roles it was placed by are still
        // there, and is filed again under the new ones.
        let has_fate = |mailbox: &MailboxId| fates.iter().any(|fate| fate.mailbox == *mailbox);
        let affected: Vec<MessageId> = self
            .messages
            .values()
            .filter(|m| m.account == account)
            .filter(|m| {
                m.mailboxes.iter().any(|b| touched.contains(b))
                    || self.servers.copy(m.id).is_some_and(|copy| copy.mailboxes.iter().any(has_fate))
                    || self.servers.requests.get(&m.id).is_some_and(|r| r.change.mailboxes().any(has_fate))
            })
            .map(|m| m.id)
            .collect();
        for &id in &affected {
            self.unindex(id);
        }
        self.mailboxes.retain(|m| m.account != account);
        self.mailboxes.extend(after);
        self.sort_mailboxes();
        for &id in &gone {
            self.index.forget(Shelf::Mailbox(id));
        }
        for id in affected {
            self.settle(organization, id, &fates);
        }

        let forgotten = self.servers.forget_progress(|(of, scope)| {
            *of == account && matches!(scope, SyncScope::Mailbox(remote) if !listed.contains(remote))
        });
        self.journal.progress.extend(forgotten);
        self.forget_sought(|(_, mailbox), _| gone.contains(mailbox));
        self.journal.accounts.insert(account);
        self.revision += 1;
        Ok(())
    }

    /// `remote` as a mailbox of `account`: the one of `before` the server calls by its name, or called so
    /// while it was yet to be made, or a new one.
    fn adopt(&mut self, account: AccountId, before: &[Mailbox], remote: RemoteMailbox) -> Mailbox {
        let RemoteMailbox { id: remote, role, name, path, within, formerly } = remote;
        let called = |name: &RemoteMailboxId| before.iter().find(|m| m.remote.as_ref() == Some(name));
        let id = match called(&remote).or_else(|| called(formerly.as_ref()?)) {
            Some(known) => known.id,
            None => {
                self.last_mailbox += 1;
                MailboxId(self.last_mailbox)
            }
        };
        Mailbox { id, account, role, name, path, within, remote: Some(remote) }
    }

    /// Files message `id`, out of every list, under its account's new mailboxes, of which `fates` says
    /// what became of those there were. A synced message whose folder took it along is forgotten; of a
    /// change yet to be made, what can still be goes on ([`Change::over`](crate::Change::over)). Mail known
    /// here alone that would be left in no folder goes to the Inbox, which every listing has.
    fn settle(&mut self, organization: Organization, id: MessageId, fates: &[Fate]) {
        let Some((account, shown)) = self.messages.get(&id).map(|m| (m.account, Placement::of(m))) else { return };
        let fate = |mailbox: &MailboxId| fates.iter().find(|fate| fate.mailbox == *mailbox);
        let filed = |mailbox: &MailboxId| fate(mailbox).map_or(Filed::Stays, |fate| fate.mail);
        let takes = |mailbox: &MailboxId| fate(mailbox).map_or(Some(*mailbox), |fate| fate.takes);
        let was_out = !self.is_in_inbox(id);
        let placement = match self.servers.copy(id).cloned() {
            Some(copy) => {
                if !copy.mailboxes.is_empty() && copy.mailboxes.iter().all(|m| filed(m) == Filed::Goes) {
                    self.forget(id);
                    return;
                }
                let waiting = self.waiting_change(id).and_then(|change| change.over(takes));
                let mut since = self.waiting_since(id);
                // A request that names a mailbox with a fate, which the server won't make as it was asked
                // or has made by now, waits again as what is left of it: asked twice, it does no more.
                let has_fate = |request: &&Request| request.change.mailboxes().any(|m| fate(m).is_some());
                let withdrawn = self.servers.requests.get(&id).filter(has_fate).cloned();
                let asked = withdrawn.and_then(|Request { change, stage }| {
                    self.servers.requests.remove(&id);
                    let (Stage::Due { at, .. } | Stage::Asked { since: at, .. }) = stage;
                    since = since.or(Some(at));
                    change.over(takes)
                });
                let server = copy.mailboxes.iter().copied().filter(|m| filed(m) == Filed::Stays).collect();
                self.keep_copy(account, id, ServerCopy { mailboxes: server, ..copy });
                self.journal.messages.insert(id);
                let base = self.base(id).unwrap_or_else(|| shown.clone());
                let now = asked.iter().chain(&waiting).fold(base.clone(), |now, change| change.applied_to(&now));
                match since.filter(|_| now != base) {
                    Some(since) => self.servers.waiting.insert(id, since),
                    None => self.servers.waiting.remove(&id),
                };
                now
            }
            None => {
                let kept = |mailbox: &MailboxId| match filed(mailbox) {
                    Filed::Stays => Some(*mailbox),
                    Filed::Leaves | Filed::Goes => takes(mailbox),
                };
                let kept: Vec<MailboxId> = shown.mailboxes.iter().filter_map(kept).collect();
                let mailboxes = match self.mailbox_with_role(account, MailboxRole::Inbox) {
                    Some(inbox) if kept.is_empty() && organization == Organization::Folders => vec![inbox.id],
                    _ => kept,
                };
                Placement { mailboxes: filing(mailboxes), flags: shown.flags }
            }
        };
        if let Some(message) = self.messages.get_mut(&id)
            && Placement::of(message) != placement
        {
            let message = Arc::make_mut(message);
            message.mailboxes = placement.mailboxes.into();
            message.flags = placement.flags;
            self.journal.messages.insert(id);
        }
        self.reindex(id);
        if was_out {
            self.let_back_in(id);
        }
    }
}

/// Whether two lists of one account's mailboxes hold the same mailboxes, in whatever order.
fn same_mailboxes(a: &[Mailbox], b: &[Mailbox]) -> bool {
    a.len() == b.len() && a.iter().all(|m| b.contains(m))
}

#[cfg(test)]
mod tests;
