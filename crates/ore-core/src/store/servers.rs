//! What the store keeps of each account's server: every synced message's copy there, found again
//! by its name on the server, how far each scope has been read, and what each server is yet to be
//! asked or sent.

use std::collections::{BTreeMap, HashSet};

use foldhash::HashMap;
use jiff::Timestamp;

use crate::{AccountId, Deletion, MessageId, Progress, RemoteRef, Request, ServerCopy, SyncScope, Upload, UploadTry};

use super::doubt::Doubt;
use super::journal::{NameKey, ScopeKey};
use super::renaming::Renamed;
use super::strays::Stray;

#[derive(Clone, Debug, Default)]
pub(super) struct Servers {
    copies: HashMap<MessageId, ServerCopy>,
    /// Each account's synced messages, by their names on its server.
    named: HashMap<AccountId, HashMap<RemoteRef, MessageId>>,
    progress: BTreeMap<ScopeKey, Progress>,
    /// The change each synced message's server is being asked to make.
    pub(super) requests: BTreeMap<MessageId, Request>,
    /// When each synced message was last changed here beyond what its server has been asked:
    /// the change that waits, its server to be asked once the hold is over and any request
    /// ahead of it answered.
    pub(super) waiting: BTreeMap<MessageId, Timestamp>,
    /// The messages deleted for good here, by their names on their servers, until each server
    /// has none of that name either.
    pub(super) doomed: BTreeMap<NameKey, Deletion>,
    /// The drafts written here whose latest save their servers lack, by the message each is
    /// filed as.
    pub(super) uploads: BTreeMap<MessageId, Upload>,
    /// The messages that may stand otherwise on their servers than here, by their names there.
    pub(super) doubts: BTreeMap<NameKey, Doubt>,
    /// The tries at uploading drafts written here that may have left a copy on the account's server that
    /// no one here was told of, which goes once it is listed; those of drafts that have left the account
    /// since, sent or thrown away, among them.
    pub(super) strays: BTreeMap<UploadTry, Stray>,
    /// The Message-IDs of messages sent that their servers have changed since Ore opened.
    pub(super) renamed: Renamed,
    /// The messages that came here beside sync, found by a search or asked for again, by their names
    /// on their servers: each arrives once sync says it came ([`ChangeSet::came`](crate::ChangeSet::came)),
    /// or, new enough, once it is read by its name.
    pub(super) beside: HashSet<NameKey>,
}

/// What is forgotten with an account, of what is kept by itself rather than with a message.
pub(super) struct Forgotten {
    /// The scopes read.
    pub scopes: Vec<ScopeKey>,
    /// The messages deleted for good.
    pub doomed: Vec<NameKey>,
    /// The uploads that may have left a copy.
    pub strays: Vec<UploadTry>,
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
        let reference = copy.reference.clone();
        if let Some(old) = self.copies.insert(message, copy) {
            named.remove(&old.reference);
        }
        named.insert(reference, message);
        true
    }

    /// Forgets `message`'s copy, if it had one, and all its server was to be asked or sent.
    pub fn forget(&mut self, account: AccountId, message: MessageId) -> Option<ServerCopy> {
        self.uploads.remove(&message);
        self.forget_copy(account, message)
    }

    /// Forgets `message`'s copy, if it had one, and what its server was to be asked of it; an
    /// upload of the draft it is filed as stays, to save it on the server anew.
    pub fn forget_copy(&mut self, account: AccountId, message: MessageId) -> Option<ServerCopy> {
        self.requests.remove(&message);
        self.waiting.remove(&message);
        let copy = self.copies.remove(&message)?;
        if let Some(named) = self.named.get_mut(&account) {
            named.remove(&copy.reference);
        }
        Some(copy)
    }

    /// Forgets all `account`'s server held and was to be asked or sent of its `messages`: the
    /// account is gone. Gives what it forgot that is kept by itself.
    pub fn forget_account(&mut self, account: AccountId, messages: &[MessageId]) -> Forgotten {
        self.named.remove(&account);
        self.doubts.retain(|(of, _), _| *of != account);
        self.beside.retain(|(of, _)| *of != account);
        for id in messages {
            self.copies.remove(id);
            self.requests.remove(id);
            self.waiting.remove(id);
            self.uploads.remove(id);
        }
        Forgotten {
            scopes: self.forget_progress(|key| key.0 == account),
            doomed: self.doomed.extract_if(.., |key, _| key.0 == account).map(|(key, _)| key).collect(),
            strays: self.strays.extract_if(.., |key, _| key.account == account).map(|(key, _)| key).collect(),
        }
    }

    pub fn progress(&self, account: AccountId, scope: &SyncScope) -> Option<&Progress> {
        self.progress.get(&(account, scope.clone()))
    }

    /// How far each scope read so far has been read, by account and scope.
    pub fn every_progress(&self) -> impl Iterator<Item = (&ScopeKey, &Progress)> {
        self.progress.iter()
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
