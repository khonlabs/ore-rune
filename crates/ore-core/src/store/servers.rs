//! What the store keeps of each account's server: every synced message's copy there, found again
//! by its name on the server, and how far each scope has been read.

use std::collections::{BTreeMap, HashMap};

use crate::{AccountId, MessageId, Progress, RemoteRef, ServerCopy, SyncScope};

use super::journal::ScopeKey;

#[derive(Clone, Debug, Default)]
pub(super) struct Servers {
    copies: HashMap<MessageId, ServerCopy>,
    /// Each account's synced messages, by their names on its server.
    named: HashMap<AccountId, HashMap<RemoteRef, MessageId>>,
    progress: BTreeMap<ScopeKey, Progress>,
}

impl Servers {
    pub fn copy(&self, message: MessageId) -> Option<&ServerCopy> {
        self.copies.get(&message)
    }

    /// The message `account`'s server calls `reference`.
    pub fn named(&self, account: AccountId, reference: &RemoteRef) -> Option<MessageId> {
        self.named.get(&account)?.get(reference).copied()
    }

    /// `account`'s synced messages, each with its copy on the server.
    pub fn of(&self, account: AccountId) -> impl Iterator<Item = (MessageId, &ServerCopy)> {
        let named = self.named.get(&account).into_iter().flatten();
        named.filter_map(|(_, id)| Some((*id, self.copies.get(id)?)))
    }

    /// Keeps `copy` as `message`'s, in place of any it had. Whether anything changed.
    ///
    /// The name must be `message`'s alone in `account`: the store forgets a message before
    /// another takes its name.
    pub fn keep(&mut self, account: AccountId, message: MessageId, copy: ServerCopy) -> bool {
        if self.copies.get(&message) == Some(&copy) {
            return false;
        }
        let named = self.named.entry(account).or_default();
        if let Some(old) = self.copies.insert(message, copy.clone()) {
            named.remove(&old.reference);
        }
        named.insert(copy.reference, message);
        true
    }

    /// Forgets `message`'s copy, if it had one.
    pub fn forget(&mut self, account: AccountId, message: MessageId) -> Option<ServerCopy> {
        let copy = self.copies.remove(&message)?;
        if let Some(named) = self.named.get_mut(&account) {
            named.remove(&copy.reference);
        }
        Some(copy)
    }

    /// Forgets all `account`'s server held: the account is gone. Gives the scopes it forgot.
    pub fn forget_account(&mut self, account: AccountId) -> Vec<ScopeKey> {
        for id in self.named.remove(&account).into_iter().flat_map(HashMap::into_values) {
            self.copies.remove(&id);
        }
        self.forget_progress(|key| key.0 == account)
    }

    pub fn progress(&self, account: AccountId, scope: &SyncScope) -> Option<&Progress> {
        self.progress.get(&(account, scope.clone()))
    }

    /// Sets how far `scope` has been read. Whether anything changed.
    pub fn set_progress(&mut self, account: AccountId, scope: SyncScope, progress: Progress) -> bool {
        let key = (account, scope);
        if self.progress.get(&key) == Some(&progress) {
            return false;
        }
        self.progress.insert(key, progress);
        true
    }

    /// Forgets how far each scope `forgotten` picks was read. Gives the scopes it forgot.
    pub fn forget_progress(&mut self, mut forgotten: impl FnMut(&ScopeKey) -> bool) -> Vec<ScopeKey> {
        let gone: Vec<ScopeKey> = self.progress.keys().filter(|key| forgotten(key)).cloned().collect();
        for key in &gone {
            self.progress.remove(key);
        }
        gone
    }
}
