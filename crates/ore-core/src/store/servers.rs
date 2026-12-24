//! What the store keeps of each account's server: every synced message's copy there, found again
//! by its name on the server, how far each scope has been read, and what each server is yet to be
//! asked or sent.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use foldhash::HashMap;
use jiff::Timestamp;

use crate::{
    Account, AccountId, Deletion, Flags, Known, MailboxId, MessageId, Organization, Progress, RemoteRef, Request,
    ServerCopy, SyncScope, Upload, UploadTry,
};

use super::doubt::Doubt;
use super::journal::{NameKey, ScopeKey};
use super::renaming::Renamed;
use super::sought::SoughtDeletion;
use super::strays::Stray;

#[derive(Clone, Debug, Default)]
pub(super) struct Servers {
    copies: HashMap<MessageId, ServerCopy>,
    /// What each account's server has of the messages here.
    held: HashMap<AccountId, Held>,
    /// The few synced messages that a sync is told of apart: the drafts, and those their servers have
    /// yet to describe, the stand-ins ([`standing_in`](super::standing_in)) among them.
    unsettled: BTreeSet<MessageId>,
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
    /// Those deleted for good here before Ore knew their names there, by the messages they were here.
    pub(super) sought: BTreeMap<MessageId, SoughtDeletion>,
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

/// An account's synced messages, by their names on its server.
#[derive(Clone, Debug, Default)]
struct Held {
    /// Those whose names there Ore doesn't know, in none of the rest ([`sought`](super::sought)).
    nameless: BTreeSet<MessageId>,
    all: Known,
    /// Those the server files in each mailbox, where mail lives in folders: such a server is read a
    /// mailbox at a time. One that has labels is read whole.
    by_folder: Option<HashMap<MailboxId, Known>>,
}

impl Held {
    fn insert(&mut self, message: MessageId, copy: &ServerCopy) {
        let Some(name) = &copy.reference else {
            self.nameless.insert(message);
            return;
        };
        self.all.insert(name.clone(), message);
        if let Some(folders) = &mut self.by_folder {
            for folder in &*copy.mailboxes {
                folders.entry(*folder).or_default().insert(name.clone(), message);
            }
        }
    }

    fn remove(&mut self, message: MessageId, copy: &ServerCopy) {
        let Some(name) = &copy.reference else {
            self.nameless.remove(&message);
            return;
        };
        self.all.remove(name);
        if let Some(folders) = &mut self.by_folder {
            for folder in &*copy.mailboxes {
                folders.entry(*folder).or_default().remove(name);
            }
        }
    }
}

/// What is forgotten with an account, of what is kept by itself rather than with a message.
pub(super) struct Forgotten {
    /// The scopes read.
    pub scopes: Vec<ScopeKey>,
    /// The messages deleted for good.
    pub doomed: Vec<NameKey>,
    /// Those of them whose names weren't known.
    pub sought: Vec<MessageId>,
    /// The uploads that may have left a copy.
    pub strays: Vec<UploadTry>,
}

impl Servers {
    pub fn copy(&self, message: MessageId) -> Option<&ServerCopy> {
        self.copies.get(&message)
    }

    /// The message `account`'s server calls `reference`.
    pub fn named(&self, account: AccountId, reference: &RemoteRef) -> Option<MessageId> {
        self.held.get(&account)?.all.message(reference)
    }

    /// `account`'s synced messages by name: those its server files in `folder`, or all of them for none.
    pub fn known(&self, account: AccountId, folder: Option<MailboxId>) -> Known {
        let held = self.held.get(&account);
        let known = held.and_then(|held| match folder {
            None => Some(&held.all),
            Some(folder) => held.by_folder.as_ref()?.get(&folder),
        });
        known.cloned().unwrap_or_default()
    }

    /// `account`'s synced messages whose names on its server Ore doesn't know.
    pub fn nameless(&self, account: AccountId) -> impl Iterator<Item = MessageId> {
        self.held.get(&account).into_iter().flat_map(|held| held.nameless.iter().copied())
    }

    /// `account`'s synced messages of names Ore knows, each with its copy on the server.
    pub fn of(&self, account: AccountId) -> impl Iterator<Item = (MessageId, &ServerCopy)> {
        let held = self.held.get(&account).into_iter().flat_map(|held| held.all.messages());
        held.filter_map(|id| Some((id, self.copies.get(&id)?)))
    }

    /// Of the messages `known`, the drafts and those yet to be described, each with its copy.
    pub fn unsettled_of(&self, known: &Known) -> impl Iterator<Item = (MessageId, &ServerCopy)> {
        let copies = self.unsettled.iter().filter_map(|id| Some((*id, self.copies.get(id)?)));
        copies.filter(|(id, copy)| copy.reference.as_ref().and_then(|name| known.message(name)) == Some(*id))
    }

    /// Has `account`'s mail held as its server is read.
    pub fn add_account(&mut self, account: &Account) {
        let in_folders = account.organization == Organization::Folders;
        self.held.insert(account.id, Held { by_folder: in_folders.then(HashMap::default), ..Held::default() });
    }

    /// Keeps `copy` as `message`'s, in place of any it had, and whether its server `described` the
    /// message. Whether anything of the copy changed.
    ///
    /// A name must be `message`'s alone in `account`: the store forgets a message before
    /// another takes its name.
    pub fn keep(&mut self, account: AccountId, message: MessageId, copy: ServerCopy, described: bool) -> bool {
        if described && !copy.flags.contains(Flags::DRAFT) {
            self.unsettled.remove(&message);
        } else {
            self.unsettled.insert(message);
        }
        if self.copies.get(&message) == Some(&copy) {
            return false;
        }
        let is_where_it_was = |old: &ServerCopy| old.reference == copy.reference && old.mailboxes == copy.mailboxes;
        let old = self.copies.get(&message);
        if let Some(held) = self.held.get_mut(&account).filter(|_| !old.is_some_and(is_where_it_was)) {
            old.into_iter().for_each(|old| held.remove(message, old));
            held.insert(message, &copy);
        }
        self.copies.insert(message, copy);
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
        self.unsettled.remove(&message);
        let copy = self.copies.remove(&message)?;
        if let Some(held) = self.held.get_mut(&account) {
            held.remove(message, &copy);
        }
        Some(copy)
    }

    /// Forgets all `account`'s server held and was to be asked or sent of its `messages`: the
    /// account is gone. Gives what it forgot that is kept by itself.
    pub fn forget_account(&mut self, account: AccountId, messages: &[MessageId]) -> Forgotten {
        self.held.remove(&account);
        self.doubts.retain(|(of, _), _| *of != account);
        self.beside.retain(|(of, _)| *of != account);
        for id in messages {
            self.copies.remove(id);
            self.unsettled.remove(id);
            self.requests.remove(id);
            self.waiting.remove(id);
            self.uploads.remove(id);
        }
        Forgotten {
            scopes: self.forget_progress(|key| key.0 == account),
            doomed: self.doomed.extract_if(.., |key, _| key.0 == account).map(|(key, _)| key).collect(),
            sought: self.sought.extract_if(.., |_, sought| sought.account == account).map(|(id, _)| id).collect(),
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
