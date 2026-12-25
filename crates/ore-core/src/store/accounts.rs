//! The accounts: added as their servers describe them, edited and put in order by the person, and
//! removed with all they hold. Each change is journaled, so whatever keeps a copy follows it; an
//! account that moves takes its mailboxes along, as the sidebar lists them by account.

use std::collections::HashMap;

use super::index::Shelf;
use crate::{
    Account, AccountEdit, AccountId, MailStore, Mailbox, MailboxId, MessageId, OutboxId, SenderAlias, StoreError,
};

/// What an account holds here alone, not on its server: lost if it is removed now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PendingWork {
    /// Messages sent that haven't gone yet: held for Undo, on their way, or failed.
    pub unsent: usize,
    /// Drafts written here whose server doesn't have them as they were last saved, or which the
    /// account keeps on this computer only.
    pub drafts: usize,
    /// Messages changed or deleted here whose server doesn't have it yet, and copies of messages
    /// sent from here its Sent doesn't have yet.
    pub changes: usize,
}

impl PendingWork {
    pub fn is_empty(self) -> bool {
        self == Self::default()
    }
}

impl MailStore {
    /// An id no account here has, nor one whose secret is listed to forget, drawn from `random`.
    /// Ids are random over the 63 bits a stored one has, never handed out in turn: a password left
    /// behind under an id that was once another account's is never taken for a new one's.
    pub fn fresh_account_id(&self, mut random: impl FnMut() -> u64) -> AccountId {
        loop {
            let id = AccountId(random() >> 1);
            if id.0 != 0 && self.account(id).is_none() && !self.secrets_to_forget.contains(&id) {
                return id;
            }
        }
    }

    /// Adds an account with its mailboxes, which must all be its own, each under a name of its own
    /// on the server if it has one. It goes last in the sidebar. A secret kept for it is its own,
    /// so is no longer listed to forget.
    pub fn add_account(&mut self, account: Account, mailboxes: Vec<Mailbox>) -> Result<(), StoreError> {
        if self.account(account.id).is_some() {
            return Err(StoreError::DuplicateAccount(account.id));
        }
        for (i, mailbox) in mailboxes.iter().enumerate() {
            if mailbox.account != account.id {
                return Err(StoreError::UnknownAccount(mailbox.account));
            }
            let earlier = &mailboxes[..i];
            if self.mailbox(mailbox.id).is_some() || earlier.iter().any(|m| m.id == mailbox.id) {
                return Err(StoreError::DuplicateMailbox(mailbox.id));
            }
            if let Some(remote) = &mailbox.remote
                && earlier.iter().any(|m| m.remote.as_ref() == Some(remote))
            {
                return Err(StoreError::DuplicateRemoteMailbox { account: account.id, mailbox: remote.clone() });
            }
        }
        self.journal.accounts.insert(account.id);
        if self.secrets_to_forget.remove(&account.id) {
            self.journal.secrets_to_forget.insert(account.id);
        }
        self.servers.add_account(&account);
        self.accounts.push(account);
        self.last_mailbox = mailboxes.iter().map(|m| m.id.0).fold(self.last_mailbox, u64::max);
        self.mailboxes.extend(mailboxes);
        self.sort_mailboxes();
        self.revision += 1;
        Ok(())
    }

    /// Takes `edit` for account `id`. Asking for what already is changes nothing.
    pub fn edit_account(&mut self, id: AccountId, edit: AccountEdit) -> Result<(), StoreError> {
        let account = self.accounts.iter_mut().find(|a| a.id == id).ok_or(StoreError::UnknownAccount(id))?;
        if account.edit(edit) {
            self.journal.accounts.insert(id);
            self.revision += 1;
        }
        Ok(())
    }

    /// The addresses `account`'s server lists it as sending from, the one new mail goes from first, in
    /// place of the aliases it had ([`Account::listed_aliases`]).
    pub fn list_senders(&mut self, account: AccountId, listed: Vec<SenderAlias>) -> Result<(), StoreError> {
        let aliases = self.account(account).ok_or(StoreError::UnknownAccount(account))?.listed_aliases(listed);
        self.edit_account(account, AccountEdit::Aliases(aliases))
    }

    /// Puts account `id` at `position` among the accounts, from the top of the sidebar; a
    /// position past the last puts it last.
    pub fn move_account(&mut self, id: AccountId, position: usize) -> Result<(), StoreError> {
        let from = self.position(id).ok_or(StoreError::UnknownAccount(id))?;
        let to = position.min(self.accounts.len() - 1);
        if from == to {
            return Ok(());
        }
        let account = self.accounts.remove(from);
        self.accounts.insert(to, account);
        // It, and each account it passed, now stands somewhere else.
        let moved = &self.accounts[from.min(to)..=from.max(to)];
        self.journal.accounts.extend(moved.iter().map(|a| a.id));
        self.sort_mailboxes();
        self.revision += 1;
        Ok(())
    }

    /// Forgets account `id` and all it holds: its mailboxes, its messages with their bodies,
    /// files, drafts and copies on the server, how far the server was read, what the server was
    /// yet to be asked, what was done to its conversations whole, and what it has in the outbox or
    /// has yet to file in its server's Sent, of which [`pending_work`](Self::pending_work) says what
    /// is here alone. Its server keeps its own copy. Its secret is listed to forget.
    pub fn remove_account(&mut self, id: AccountId) -> Result<(), StoreError> {
        let position = self.position(id).ok_or(StoreError::UnknownAccount(id))?;
        let mailboxes: Vec<MailboxId> = self.mailboxes_of(id).map(|m| m.id).collect();
        let messages: Vec<MessageId> = self.messages.extract_if(|_, m| m.account == id).map(|(id, _)| id).collect();
        let mut queued: Vec<OutboxId> =
            self.outbox.extract_if(.., |_, q| q.draft.account == id).map(|(id, _)| id).collect();
        queued.extend(self.sent_copies.extract_if(.., |_, copy| copy.account() == id).map(|(id, _)| id));
        queued.extend(self.leftovers.extract_if(.., |_, left| left.account == id).map(|(id, _)| id));
        self.awaited.remove(&id);
        self.drafts.retain(|_, draft| draft.account != id);
        self.snoozes.retain(|message, _| self.messages.contains_key(message));
        self.mutes.retain(|message| self.messages.contains_key(message));
        let forgotten = self.servers.forget_account(id, &messages);
        self.journal.deeds.extend(self.deeds.forget_account(id));
        let shelves = mailboxes.into_iter().map(Shelf::Mailbox).chain([Shelf::Kept(id), Shelf::Flagged(id)]);
        shelves.for_each(|shelf| self.index.forget(shelf));
        self.threads.forget(id);
        self.mailboxes.retain(|m| m.account != id);
        self.accounts.remove(position);
        self.alike.forget_unsaid();
        self.secrets_to_forget.insert(id);

        // Each record goes: the account and every message, outbox message and scope it had. Each
        // account below it moves up one.
        self.journal.accounts.insert(id);
        self.journal.accounts.extend(self.accounts[position..].iter().map(|a| a.id));
        self.journal.messages.extend(messages);
        self.journal.outbox.extend(queued);
        self.journal.progress.extend(forgotten.scopes);
        self.journal.doomed.extend(forgotten.doomed);
        self.journal.sought.extend(forgotten.sought);
        self.journal.strays.extend(forgotten.strays);
        self.journal.secrets_to_forget.insert(id);
        let messages = &self.messages;
        self.journal.bodies.retain(|message, _| messages.contains_key(message));
        self.journal.files.retain(|(message, _), _| messages.contains_key(message));
        self.revision += 1;
        self.text_revision += 1;
        Ok(())
    }

    /// The accounts not here whose secret the system's credential store may still keep: each
    /// removed, or signed in to and never added, until the credential store is found to keep none
    /// ([`secret_forgotten`](Self::secret_forgotten)). Saved with the rest, so a secret that
    /// couldn't be forgotten (a store locked, Ore quit first) is forgotten another time.
    pub fn secrets_to_forget(&self) -> impl Iterator<Item = AccountId> + '_ {
        self.secrets_to_forget.iter().copied()
    }

    /// Lists account `id`'s secret to forget: the credential store may keep one though Ore has no
    /// account `id`, as a sign-in for an account not yet added is about to keep one, or kept one
    /// for an account removed meanwhile. An account here keeps its secret: asking for one changes
    /// nothing.
    pub fn list_secret_to_forget(&mut self, id: AccountId) {
        if self.account(id).is_none() && self.secrets_to_forget.insert(id) {
            self.journal.secrets_to_forget.insert(id);
        }
    }

    /// The credential store keeps no secret for account `id`: it is listed to forget no more.
    pub fn secret_forgotten(&mut self, id: AccountId) {
        if self.secrets_to_forget.remove(&id) {
            self.journal.secrets_to_forget.insert(id);
        }
    }

    /// What account `id` holds here alone, which removing it would lose.
    pub fn pending_work(&self, id: AccountId) -> PendingWork {
        PendingWork {
            unsent: self.outbox.values().filter(|queued| queued.draft.account == id).count(),
            drafts: self
                .drafts
                .iter()
                .filter(|(message, draft)| draft.account == id && self.is_here_alone(**message))
                .count(),
            changes: self.unsent_changes(id) + self.sent_copies.values().filter(|copy| copy.account() == id).count(),
        }
    }

    /// Account `id`'s place among the accounts, from the top of the sidebar.
    pub(super) fn position(&self, id: AccountId) -> Option<usize> {
        self.accounts.iter().position(|a| a.id == id)
    }

    /// Puts the mailboxes in sidebar order: by account, then role, then path.
    pub(super) fn sort_mailboxes(&mut self) {
        let order: HashMap<AccountId, usize> = self.accounts.iter().enumerate().map(|(i, a)| (a.id, i)).collect();
        self.mailboxes
            .sort_by(|a, b| (order.get(&a.account), a.role, &a.path).cmp(&(order.get(&b.account), b.role, &b.path)));
    }
}

#[cfg(test)]
mod tests;
