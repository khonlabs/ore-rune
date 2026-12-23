//! The mailboxes each account's server lists. A listing is taken as the account's mailboxes now:
//! a mailbox keeps its place in Ore under the server's name for it, however it is renamed, recast or
//! thrown away, one listed for the first time is made, and one no longer listed goes. Synced mail goes
//! with a folder gone (the server took it along) and loses a label gone. Where its name outlives a
//! move, it may have been moved out of the folder before that went: it is filed nowhere until its
//! server says ([`MailStore::doubt_unfiled`]). Mail known here alone is
//! never lost: it moves to the mailbox that now plays the part the gone one played, or, in an
//! account of folders where none does, to the Inbox.

use crate::{
    AccountId, MailStore, Mailbox, MailboxId, MailboxRole, MessageId, Organization, Placement, RemoteMailbox,
    RemoteMailboxId, Request, ServerCopy, Stage, StoreError, SyncScope,
};

use super::filing;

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
        // What becomes of each mailbox there was: kept as it was, recast, or gone. Mail can no
        // longer be filed in one gone, nor in one recast as a mailbox whose contents follow from
        // the rest; mail known here alone in one gone moves to the mailbox playing its part.
        let mut gone = Vec::new();
        let mut recast = Vec::new();
        let mut unfiled: Vec<(MailboxId, Option<MailboxRole>)> = Vec::new();
        for mailbox in &before {
            match after.iter().find(|a| a.id == mailbox.id) {
                None => {
                    gone.push(mailbox.id);
                    unfiled.push((mailbox.id, Some(mailbox.role)));
                }
                Some(now) if now.role != mailbox.role || now.within != mailbox.within => {
                    recast.push(mailbox.id);
                    if now.role.is_derived() {
                        unfiled.push((mailbox.id, None));
                    }
                }
                Some(_) => {}
            }
        }
        let listed: Vec<RemoteMailboxId> = after.iter().filter_map(|m| m.remote.clone()).collect();

        // Each message filed in a mailbox gone or recast, or whose server is being asked to file it
        // in or out of one mail can no longer be filed in, leaves every list it shows in while the
        // roles it was placed by are still there, and is filed again under the new ones.
        let touched: Vec<MailboxId> = gone.iter().chain(&recast).copied().collect();
        let is_unfiled = |mailbox: &MailboxId| unfiled.iter().any(|(id, _)| id == mailbox);
        let affected: Vec<MessageId> = self
            .messages
            .values()
            .filter(|m| m.account == account)
            .filter(|m| {
                m.mailboxes.iter().any(|b| touched.contains(b))
                    || self.servers.copy(m.id).is_some_and(|copy| copy.mailboxes.iter().any(is_unfiled))
                    || self.servers.requests.get(&m.id).is_some_and(|r| r.change.mailboxes().any(is_unfiled))
            })
            .map(|m| m.id)
            .collect();
        for &id in &affected {
            self.unindex(id);
        }
        self.mailboxes.retain(|m| m.account != account);
        self.mailboxes.extend(after);
        self.sort_mailboxes();
        let successors: Vec<(MailboxId, Option<MailboxId>)> =
            unfiled.iter().map(|&(id, role)| (id, role.and_then(|role| self.successor(account, role)))).collect();
        for &id in &gone {
            self.index.forget_mailbox(id);
        }
        for id in affected {
            self.settle(organization, id, &successors);
        }

        let forgotten = self.servers.forget_progress(|(of, scope)| {
            *of == account && matches!(scope, SyncScope::Mailbox(remote) if !listed.contains(remote))
        });
        self.journal.progress.extend(forgotten);
        self.journal.accounts.insert(account);
        self.revision += 1;
        Ok(())
    }

    /// `remote` as a mailbox of `account`: the one of `before` the server calls by its name, or a
    /// new one.
    fn adopt(&mut self, account: AccountId, before: &[Mailbox], remote: RemoteMailbox) -> Mailbox {
        let id = match before.iter().find(|m| m.remote.as_ref() == Some(&remote.id)) {
            Some(known) => known.id,
            None => {
                self.last_mailbox += 1;
                MailboxId(self.last_mailbox)
            }
        };
        let RemoteMailbox { id: remote, role, name, path, within } = remote;
        Mailbox { id, account, role, name, path, within, remote: Some(remote) }
    }

    /// The mailbox of `account` that now plays `role`, for mail known here alone in a gone one to
    /// move to. None for a folder of the person's own: no other plays its part.
    fn successor(&self, account: AccountId, role: MailboxRole) -> Option<MailboxId> {
        if role == MailboxRole::Custom {
            return None;
        }
        self.mailbox_with_role(account, role).map(|m| m.id)
    }

    /// Files message `id`, out of every list, under its account's new mailboxes; `successors` names
    /// each mailbox mail can no longer be filed in, with the one mail known here alone moves to.
    /// A synced message the server held only in such folders, and called by them, is forgotten, as the
    /// server takes a folder's mail along; of a change that names such a mailbox, what can still be made goes on
    /// ([`Change::without`]). Mail known here alone that would be left in no folder goes to the
    /// Inbox, which every listing has.
    fn settle(&mut self, organization: Organization, id: MessageId, successors: &[(MailboxId, Option<MailboxId>)]) {
        let Some((account, shown)) = self.messages.get(&id).map(|m| (m.account, Placement::of(m))) else { return };
        let is_unfiled = |mailbox: &MailboxId| successors.iter().any(|(unfiled, _)| unfiled == mailbox);
        let placement = match self.servers.copy(id).cloned() {
            Some(copy) => {
                let held_only_there = !copy.mailboxes.is_empty() && copy.mailboxes.iter().all(is_unfiled);
                if held_only_there && self.names_by_mailbox(account) {
                    self.forget(id);
                    return;
                }
                let waiting = self.waiting_change(id).and_then(|change| change.without(is_unfiled));
                let mut since = self.waiting_since(id);
                // A request that names one, which the server won't make or has by now, waits again as
                // what is left of it.
                let names_unfiled = |request: &Request| request.change.mailboxes().any(is_unfiled);
                let withdrawn = self.servers.requests.get(&id).filter(|request| names_unfiled(request)).cloned();
                let asked = withdrawn.and_then(|Request { change, stage }| {
                    self.servers.requests.remove(&id);
                    let (Stage::Due { at, .. } | Stage::Asked { since: at, .. }) = stage;
                    since = since.or(Some(at));
                    change.without(is_unfiled)
                });
                let server = copy.mailboxes.iter().copied().filter(|m| !is_unfiled(m)).collect();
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
                let kept: Vec<MailboxId> = shown
                    .mailboxes
                    .iter()
                    .filter_map(|m| match successors.iter().find(|(unfiled, _)| unfiled == m) {
                        Some((_, successor)) => *successor,
                        None => Some(*m),
                    })
                    .collect();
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
            message.mailboxes = placement.mailboxes;
            message.flags = placement.flags;
            self.journal.messages.insert(id);
        }
        self.reindex(id);
    }
}

/// Whether two lists of one account's mailboxes hold the same mailboxes, in whatever order.
fn same_mailboxes(a: &[Mailbox], b: &[Mailbox]) -> bool {
    a.len() == b.len() && a.iter().all(|m| b.contains(m))
}

#[cfg(test)]
mod tests;
