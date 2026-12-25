//! What a store is saved as, for whatever keeps a copy of it on disk: the changes it hands over as
//! they are made ([`MailStore::take_changes`]), and everything it is built from again as Ore opens
//! ([`MailStore::restore`]).

use std::collections::{BTreeMap, BTreeSet};

use jiff::Timestamp;

use super::MailStore;
use super::journal::{AccountRecord, Changes, Journal, MessageRecord, OutboxRecord};
use crate::{
    Account, AccountId, Deed, DeedId, Deletion, Draft, Leftover, Mailbox, MailboxId, MessageId, NewMessage, OutboxId,
    Progress, Queued, RemoteRef, Request, SentCopy, ServerCopy, SoughtDeletion, StoreError, SyncScope, Upload,
    UploadTry,
};

/// Everything a store keeps beside its messages, as it was saved: what [`MailStore::restore`] builds one
/// from, with each [`SavedMessage`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Saved {
    /// Each account with its mailboxes, the accounts in sidebar order.
    pub accounts: Vec<(Account, Vec<Mailbox>)>,
    /// Each draft written here, with the message it is filed as.
    pub drafts: Vec<(MessageId, Draft)>,
    /// The messages sent and not yet gone, each as it stood when it was saved.
    pub outbox: Vec<Queued>,
    /// The messages gone whose copy for Sent was yet to be filed on their server.
    pub sent_copies: Vec<SentCopy>,
    /// What messages gone from the outbox may have left on their servers, yet to be taken away.
    pub leftovers: Vec<Leftover>,
    /// How far each account's server has been read, scope by scope.
    pub progress: Vec<(AccountId, SyncScope, Progress)>,
    /// The change each synced message's server was being asked to make.
    pub requests: Vec<(MessageId, Request)>,
    /// When each synced message was last changed here beyond what its server had been asked.
    pub waiting: Vec<(MessageId, Timestamp)>,
    /// The messages deleted for good here that their servers may have still, by their names there.
    pub doomed: Vec<(AccountId, RemoteRef, Deletion)>,
    /// Those deleted before their names were known, by the messages they were here.
    pub sought: Vec<(MessageId, MailboxId, SoughtDeletion)>,
    /// Where uploading each draft written here stood whose latest save its server lacked.
    pub uploads: Vec<(MessageId, Upload)>,
    /// The drafts an upload of may have left a copy on their account's server that no one here was
    /// told of, each with when the last went.
    pub strays: Vec<(UploadTry, Timestamp)>,
    /// The accounts not here whose secret the system's credential store was yet to forget.
    pub secrets_to_forget: Vec<AccountId>,
    /// When each snoozed message was to come back to its inbox.
    pub snoozes: Vec<(MessageId, Timestamp)>,
    /// The messages muted with their conversations.
    pub mutes: Vec<MessageId>,
    /// What was done to conversations whole, to be done to what of them Ore lacked.
    pub deeds: Vec<(DeedId, Deed)>,
    /// The last id a mailbox was given, one gone since among them.
    pub last_mailbox: Option<MailboxId>,
    /// The last id a message was given, one gone since among them.
    pub last_message: Option<MessageId>,
}

/// A message as it was saved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedMessage {
    /// The id it was given.
    pub id: MessageId,
    pub message: NewMessage,
    /// Its copy on its server, where it is synced.
    pub server: Option<ServerCopy>,
}

impl MailStore {
    /// A store holding what was `saved` and `messages`, given in the order they came: its conversations
    /// and lists are worked out again. Each message is asked for once the one before it is in, so years of
    /// them are never held twice; one that couldn't be read ends it, saying why.
    ///
    /// A message that was on its way out may have arrived: its server is asked, or it waits for the person
    /// ([`Phase::reopened`](crate::Phase::reopened)); what a server was being asked is asked again
    /// ([`Stage::reopened`](crate::Stage::reopened)). Having come from where it was saved, none of it is a
    /// change to save, but for a draft that came with fewer files than it was saved with
    /// ([`list_files_left`](Self::list_files_left)).
    pub fn restore<E: From<StoreError>>(
        mut saved: Saved,
        messages: impl IntoIterator<Item = Result<SavedMessage, E>>,
    ) -> Result<Self, E> {
        let mut store = Self::new();
        for (account, mailboxes) in std::mem::take(&mut saved.accounts) {
            store.add_account(account, mailboxes)?;
        }
        for message in messages {
            store.restore_message(message?)?;
        }
        store.index_all();
        store.restore_beside(saved)?;
        Ok(store)
    }

    fn restore_message(&mut self, saved: SavedMessage) -> Result<(), StoreError> {
        let SavedMessage { id, message, server } = saved;
        if self.messages.contains_key(&id) {
            return Err(StoreError::DuplicateMessage(id));
        }
        self.check(&message)?;
        self.take_in(id, message);
        server.map_or(Ok(()), |copy| self.restore_copy(id, copy))
    }

    /// Takes back all that was `saved` beside the accounts and their messages, which are in.
    fn restore_beside(&mut self, saved: Saved) -> Result<(), StoreError> {
        for (id, draft) in saved.drafts {
            match self.messages.get(&id) {
                Some(message) if message.account == draft.account => self.drafts.insert(id, draft),
                _ => return Err(StoreError::UnknownMessage(id)),
            };
        }
        for queued in saved.outbox {
            self.restore_queued(queued)?;
        }
        for copy in saved.sent_copies {
            self.restore_sent_copy(copy)?;
        }
        for leftover in saved.leftovers {
            self.restore_leftover(leftover)?;
        }
        for (account, scope, progress) in saved.progress {
            self.restore_progress(account, scope, progress)?;
        }
        for (id, request) in saved.requests {
            self.restore_request(id, request)?;
        }
        for (id, since) in saved.waiting {
            self.restore_waiting(id, since)?;
        }
        for (account, reference, deletion) in saved.doomed {
            self.restore_doom(account, reference, deletion)?;
        }
        for (id, mailbox, sought) in saved.sought {
            self.restore_sought((id, mailbox), sought)?;
        }
        for (id, upload) in saved.uploads {
            self.restore_upload(id, upload)?;
        }
        for (upload, since) in saved.strays {
            self.restore_stray(upload, since)?;
        }
        for id in saved.secrets_to_forget {
            self.list_secret_to_forget(id);
        }
        for (id, until) in saved.snoozes {
            self.restore_snooze(id, until)?;
        }
        for id in saved.mutes {
            self.restore_mute(id)?;
        }
        for (id, deed) in saved.deeds {
            self.restore_deed(id, deed)?;
        }
        self.last_mailbox = self.last_mailbox.max(saved.last_mailbox.map_or(0, |id| id.0));
        self.last_message = self.last_message.max(saved.last_message.map_or(0, |id| id.0));
        self.restore_stand_ins();
        self.journal = Journal::default();
        self.list_files_left();
        Ok(())
    }

    /// Puts `other` in this store's place as a newer state of it: the revision moves on past
    /// both, so nothing derived from either is taken for current. Changes not yet taken from
    /// this store go with it.
    pub fn replace(&mut self, other: MailStore) {
        let revision = self.revision.max(other.revision) + 1;
        let text_revision = self.text_revision.max(other.text_revision) + 1;
        *self = other;
        self.revision = revision;
        self.marks = 0;
        self.text_revision = text_revision;
    }

    /// What changed since the changes were last taken, each record as it now stands, and the
    /// bodies and files that came meanwhile, for whatever saves the store.
    pub fn take_changes(&mut self) -> Changes {
        let journal = std::mem::take(&mut self.journal);
        let is_here = |id: &MessageId| self.messages.contains_key(id);
        Changes {
            last_mailbox: (!journal.accounts.is_empty()).then_some(MailboxId(self.last_mailbox)),
            last_message: (!journal.messages.is_empty()).then_some(MessageId(self.last_message)),
            accounts: recorded(journal.accounts, |id| self.account_record(*id)),
            messages: recorded(journal.messages, |id| self.message_record(*id)),
            outbox: recorded(journal.outbox, |id| self.outbox_record(*id)),
            bodies: journal.bodies.into_iter().filter(|(id, _)| is_here(id)).collect(),
            files: journal.files.into_iter().filter(|((id, _), _)| is_here(id)).collect(),
            progress: recorded(journal.progress, |(account, scope)| self.servers.progress(*account, scope).cloned()),
            doomed: recorded(journal.doomed, |name| self.servers.doomed.get(name).cloned()),
            sought: recorded(journal.sought, |key| self.servers.sought.get(key).cloned()),
            strays: recorded(journal.strays, |upload| self.servers.strays.get(upload).map(|stray| stray.since())),
            deeds: recorded(journal.deeds, |id| self.deeds.kept.get(id).cloned()),
            secrets_to_forget: recorded(journal.secrets_to_forget, |id| self.secrets_to_forget.contains(id)),
        }
    }

    fn account_record(&self, id: AccountId) -> Option<AccountRecord> {
        let position = self.position(id)?;
        let mailboxes = self.mailboxes_of(id).cloned().collect();
        Some(AccountRecord { position, account: self.accounts[position].clone(), mailboxes })
    }

    fn message_record(&self, id: MessageId) -> Option<MessageRecord> {
        Some(MessageRecord {
            message: self.messages.get(&id)?.clone(),
            draft: self.drafts.get(&id).cloned(),
            server: self.servers.copy(id).cloned(),
            request: self.servers.requests.get(&id).cloned(),
            waiting: self.servers.waiting.get(&id).copied(),
            upload: self.servers.uploads.get(&id).cloned(),
            snoozed: self.snoozes.get(&id).copied(),
            muted: self.mutes.contains(&id),
        })
    }

    fn outbox_record(&self, id: OutboxId) -> Option<OutboxRecord> {
        let queued = self.outbox.get(&id).cloned().map(OutboxRecord::Queued);
        let copy = || self.sent_copies.get(&id).cloned().map(OutboxRecord::Copy);
        let leftover = || self.leftovers.get(&id).cloned().map(OutboxRecord::Leftover);
        queued.or_else(copy).or_else(leftover)
    }
}

/// Each of `changed` as `now` says it stands.
fn recorded<K: Ord, R>(changed: BTreeSet<K>, now: impl Fn(&K) -> R) -> BTreeMap<K, R> {
    changed
        .into_iter()
        .map(|key| {
            let record = now(&key);
            (key, record)
        })
        .collect()
}
