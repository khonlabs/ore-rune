//! What changed in the store since it was last asked, for whatever keeps a copy of it (the
//! database) to change the same way. The store notes only which records changed; taking the
//! changes reads each record as it now stands, so a message read, flagged and archived within
//! one frame is written once, as it ended up.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use jiff::Timestamp;

use crate::{
    Account, AccountId, Body, Deed, DeedId, Deletion, Draft, DraftId, Leftover, Mailbox, MailboxId, Message, MessageId,
    OutboxId, Progress, Queued, RemoteRef, Request, SentCopy, ServerCopy, SyncScope, Upload,
};

use super::strays::DraftKey;

/// Which records changed since the changes were last taken, and the bodies and files that came
/// meanwhile: the store keeps neither itself, so each waits here until it is taken.
#[derive(Clone, Debug, Default)]
pub(super) struct Journal {
    pub accounts: BTreeSet<AccountId>,
    pub messages: BTreeSet<MessageId>,
    pub outbox: BTreeSet<OutboxId>,
    /// Each body that came, or none where the one there was is forgotten, with the message's files.
    pub bodies: BTreeMap<MessageId, Option<Body>>,
    pub files: BTreeMap<FileKey, Arc<[u8]>>,
    /// The scopes whose progress changed: read further, or forgotten.
    pub progress: BTreeSet<ScopeKey>,
    /// The messages deleted for good whose deleting moved on, or is over.
    pub doomed: BTreeSet<NameKey>,
    /// The deeds noted or over.
    pub deeds: BTreeSet<DeedId>,
    /// The drafts whose uploads may have left a copy on their server, or no longer may.
    pub strays: BTreeSet<DraftKey>,
    /// The accounts whose secret was listed to forget, or is listed no more.
    pub secrets_to_forget: BTreeSet<AccountId>,
}

/// One scope of one account's server.
pub(super) type ScopeKey = (AccountId, SyncScope);

/// A message by what its account's server calls it, here or not.
pub(super) type NameKey = (AccountId, RemoteRef);

/// One of a message's files: the message, and the file's part in it.
pub(super) type FileKey = (MessageId, String);

/// An account as it now stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountRecord {
    /// Its place among the accounts, from the top of the sidebar.
    pub position: usize,
    pub account: Account,
    /// Its mailboxes, in sidebar order.
    pub mailboxes: Vec<Mailbox>,
}

/// A message as it now stands, with what is kept beside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct MessageRecord {
    pub message: Message,
    /// The draft it is filed for, when it is one written here.
    pub draft: Option<Draft>,
    /// Its copy on its server, when it is synced.
    pub server: Option<ServerCopy>,
    /// The change its server is being asked to make, when there is one.
    pub request: Option<Request>,
    /// When it was last changed here beyond what its server has been asked, when it was.
    pub waiting: Option<Timestamp>,
    /// Where uploading the draft it is filed as stands, while its server lacks the latest save.
    pub upload: Option<Upload>,
    /// When it comes back to its inbox, while it is snoozed.
    pub snoozed: Option<Timestamp>,
    /// Whether it is muted with its conversation.
    pub muted: bool,
}

/// A message of the outbox as it now stands: on its way, gone with its copy for Sent yet to be
/// filed on its server, or out of the outbox with what it left on its server yet to be taken away.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum OutboxRecord {
    Queued(Queued),
    Copy(SentCopy),
    Leftover(Leftover),
}

/// The store's changes, each record as it last stood: an account with its mailboxes or an account
/// gone, a message with the draft it is filed for, its copy on its server and what the server is
/// yet to be asked or sent of it, a message gone for good, a message in the outbox, its copy for
/// Sent yet to be filed, what it left on its server yet to be taken away, or nothing left of it, a
/// body or a file that came or is forgotten, how far a scope of a server has been read or that it is
/// read no more, a message to delete for good from a server or one deleted, a draft whose uploads may
/// have left a copy on its server or no longer may, what was done to a conversation whole or that it
/// is over, and an account not here whose secret is still to forget or is forgotten. An account gone
/// has each of its messages, outbox messages, scopes, messages to delete, such drafts and deeds gone
/// among them too, and its secret listed to forget. Applying them in any order leaves a copy as the
/// store is, but for one rule: a record's account comes before it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    accounts: BTreeMap<AccountId, Option<AccountRecord>>,
    messages: BTreeMap<MessageId, Option<MessageRecord>>,
    outbox: BTreeMap<OutboxId, Option<OutboxRecord>>,
    bodies: BTreeMap<MessageId, Option<Body>>,
    files: BTreeMap<FileKey, Arc<[u8]>>,
    progress: BTreeMap<ScopeKey, Option<Progress>>,
    doomed: BTreeMap<NameKey, Option<Deletion>>,
    deeds: BTreeMap<DeedId, Option<Deed>>,
    /// When the last upload of each went that may have left a copy; none once none may have.
    strays: BTreeMap<DraftKey, Option<Timestamp>>,
    /// Whether each account's secret is now listed to forget.
    secrets_to_forget: BTreeMap<AccountId, bool>,
    /// The last id a mailbox was given, where accounts are among them.
    last_mailbox: Option<MailboxId>,
    /// The last id a message was given, where messages are among them.
    last_message: Option<MessageId>,
}

impl Changes {
    pub fn is_empty(&self) -> bool {
        self.accounts.is_empty()
            && self.messages.is_empty()
            && self.outbox.is_empty()
            && self.bodies.is_empty()
            && self.files.is_empty()
            && self.progress.is_empty()
            && self.doomed.is_empty()
            && self.deeds.is_empty()
            && self.strays.is_empty()
            && self.secrets_to_forget.is_empty()
    }

    /// Accounts added, edited or moved, as they now are.
    pub fn accounts(&self) -> impl Iterator<Item = &AccountRecord> {
        self.accounts.values().flatten()
    }

    /// Accounts removed, with all they held.
    pub fn removed_accounts(&self) -> impl Iterator<Item = AccountId> + '_ {
        self.accounts.iter().filter(|(_, record)| record.is_none()).map(|(id, _)| *id)
    }

    /// Messages added or changed, as they now are.
    pub fn messages(&self) -> impl Iterator<Item = &Message> {
        self.messages.values().flatten().map(|record| &record.message)
    }

    /// The draft `message` is filed for, when it is among them and is one written here; a message
    /// among them without one is no draft (any more).
    pub fn draft(&self, message: MessageId) -> Option<&Draft> {
        self.record(message)?.draft.as_ref()
    }

    /// `message`'s copy on its server, when it is among them and is synced; a message among them
    /// without one is known here alone.
    pub fn server_copy(&self, message: MessageId) -> Option<&ServerCopy> {
        self.record(message)?.server.as_ref()
    }

    /// The change `message`'s server is being asked to make, when it is among them and there is
    /// one.
    pub fn request(&self, message: MessageId) -> Option<&Request> {
        self.record(message)?.request.as_ref()
    }

    /// When `message` was last changed here beyond what its server has been asked, when it is
    /// among them and was.
    pub fn waiting(&self, message: MessageId) -> Option<Timestamp> {
        self.record(message)?.waiting
    }

    /// Where uploading the draft `message` is filed as stands, when it is among them and its
    /// server lacks the draft's latest save.
    pub fn upload(&self, message: MessageId) -> Option<&Upload> {
        self.record(message)?.upload.as_ref()
    }

    /// When `message` comes back to its inbox, when it is among them and snoozed.
    pub fn snoozed(&self, message: MessageId) -> Option<Timestamp> {
        self.record(message)?.snoozed
    }

    /// Whether `message` is among them and muted with its conversation.
    pub fn muted(&self, message: MessageId) -> bool {
        self.record(message).is_some_and(|record| record.muted)
    }

    /// The last id a mailbox was given, where accounts are among them: one of theirs or a later
    /// one's, gone since or not.
    pub fn last_mailbox(&self) -> Option<MailboxId> {
        self.last_mailbox
    }

    /// The last id a message was given, where messages are among them: theirs or a later one's,
    /// gone since or not.
    pub fn last_message(&self) -> Option<MessageId> {
        self.last_message
    }

    /// Messages gone for good, with their bodies.
    pub fn removed(&self) -> impl Iterator<Item = MessageId> + '_ {
        self.messages.iter().filter(|(_, message)| message.is_none()).map(|(id, _)| *id)
    }

    /// Messages put in the outbox or moved on in it, as they now are.
    pub fn queued(&self) -> impl Iterator<Item = &Queued> {
        self.outbox.values().filter_map(|record| match record {
            Some(OutboxRecord::Queued(queued)) => Some(queued),
            _ => None,
        })
    }

    /// Messages that went whose copy for Sent is yet to be filed on their server, as they now
    /// are: each kept in the outbox's place.
    pub fn sent_copies(&self) -> impl Iterator<Item = &SentCopy> {
        self.outbox.values().filter_map(|record| match record {
            Some(OutboxRecord::Copy(copy)) => Some(copy),
            _ => None,
        })
    }

    /// What messages gone from the outbox may have left on their servers, yet to be taken away, as
    /// that now stands: each kept in the outbox's place.
    pub fn leftovers(&self) -> impl Iterator<Item = &Leftover> {
        self.outbox.values().filter_map(|record| match record {
            Some(OutboxRecord::Leftover(leftover)) => Some(leftover),
            _ => None,
        })
    }

    /// Messages gone from the outbox, for which nothing more is to be done: gone (and their copy
    /// filed, where Ore files it), taken back or thrown away (and nothing of them left on a server).
    pub fn unqueued(&self) -> impl Iterator<Item = OutboxId> + '_ {
        self.outbox.iter().filter(|(_, record)| record.is_none()).map(|(id, _)| *id)
    }

    /// Bodies that came, each for a message that is still there.
    pub fn bodies(&self) -> impl Iterator<Item = (MessageId, &Body)> {
        self.bodies.iter().filter_map(|(id, body)| Some((*id, body.as_ref()?)))
    }

    /// The body of `message` among them, if one came.
    pub fn body(&self, message: MessageId) -> Option<&Body> {
        self.bodies.get(&message)?.as_ref()
    }

    /// Messages whose body is forgotten, with the bytes of their files: each says something else on
    /// its server now. A file of one among [`files`](Self::files) came since.
    pub fn forgotten_bodies(&self) -> impl Iterator<Item = MessageId> + '_ {
        self.bodies.iter().filter(|(_, body)| body.is_none()).map(|(id, _)| *id)
    }

    /// Files that came, each of a message that is still there: the message, the file's part in
    /// it, and its bytes.
    pub fn files(&self) -> impl Iterator<Item = (MessageId, &str, &[u8])> {
        self.files.iter().map(|((message, part), data)| (*message, part.as_str(), &data[..]))
    }

    /// The bytes of `message`'s file `part` among them, if they came.
    pub fn file(&self, message: MessageId, part: &str) -> Option<&Arc<[u8]>> {
        self.files.get(&(message, part.to_owned()))
    }

    /// Scopes read further, each with how far it has now been read.
    pub fn progress(&self) -> impl Iterator<Item = (AccountId, &SyncScope, &Progress)> {
        self.progress.iter().filter_map(|((account, scope), progress)| Some((*account, scope, progress.as_ref()?)))
    }

    /// Scopes read no more: their mailbox is gone, their names went stale, or their account is
    /// gone.
    pub fn removed_progress(&self) -> impl Iterator<Item = (AccountId, &SyncScope)> {
        self.progress.iter().filter(|(_, progress)| progress.is_none()).map(|((account, scope), _)| (*account, scope))
    }

    /// Messages deleted for good here, by their names on their servers, each with where deleting it
    /// there stands.
    pub fn doomed(&self) -> impl Iterator<Item = (AccountId, &RemoteRef, &Deletion)> {
        self.doomed.iter().filter_map(|((account, name), deletion)| Some((*account, name, deletion.as_ref()?)))
    }

    /// Messages no longer remembered as deleted for good: their servers have none of that name any
    /// more, refused to delete them, or had them put back elsewhere, or their account is gone.
    pub fn undoomed(&self) -> impl Iterator<Item = (AccountId, &RemoteRef)> {
        self.doomed.iter().filter(|(_, deletion)| deletion.is_none()).map(|((account, name), _)| (*account, name))
    }

    /// What was done to conversations whole, newly kept for what is to come of each.
    pub fn deeds(&self) -> impl Iterator<Item = (DeedId, &Deed)> {
        self.deeds.iter().filter_map(|(id, deed)| Some((*id, deed.as_ref()?)))
    }

    /// Deeds over: done to all their servers have, or taken back, or their account is gone.
    pub fn deeds_over(&self) -> impl Iterator<Item = DeedId> + '_ {
        self.deeds.iter().filter(|(_, deed)| deed.is_none()).map(|(id, _)| *id)
    }

    /// Drafts written here whose uploads may have left a copy on their account's server that no one
    /// here was told of, each with when the last went.
    pub fn strays(&self) -> impl Iterator<Item = (AccountId, &DraftId, Timestamp)> {
        self.strays.iter().filter_map(|((account, draft), since)| Some((*account, draft, (*since)?)))
    }

    /// Drafts whose uploads left no such copy, or none that is there any more, or whose account is
    /// gone.
    pub fn no_strays(&self) -> impl Iterator<Item = (AccountId, &DraftId)> {
        self.strays.iter().filter(|(_, since)| since.is_none()).map(|((account, draft), _)| (*account, draft))
    }

    /// Accounts not here whose secret the system's credential store may still keep, newly listed
    /// to forget.
    pub fn secrets_to_forget(&self) -> impl Iterator<Item = AccountId> + '_ {
        self.secrets_to_forget.iter().filter(|(_, listed)| **listed).map(|(id, _)| *id)
    }

    /// Accounts whose secret is listed to forget no more: forgotten, or theirs again.
    pub fn secrets_forgotten(&self) -> impl Iterator<Item = AccountId> + '_ {
        self.secrets_to_forget.iter().filter(|(_, listed)| !**listed).map(|(id, _)| *id)
    }

    /// These changes followed by `later`: where both have a record, `later`'s stands, and a
    /// message gone for good takes its body and files with it, as a body forgotten takes its files.
    /// What a copy that missed some changes (a write that failed) needs to catch up.
    pub fn merge(&mut self, later: Changes) {
        self.accounts.extend(later.accounts);
        for (id, record) in later.messages {
            if record.is_none() {
                self.bodies.remove(&id);
                self.files.retain(|(of, _), _| *of != id);
            }
            self.messages.insert(id, record);
        }
        self.outbox.extend(later.outbox);
        self.files.retain(|(of, _), _| !matches!(later.bodies.get(of), Some(None)));
        self.bodies.extend(later.bodies);
        self.files.extend(later.files);
        self.progress.extend(later.progress);
        self.doomed.extend(later.doomed);
        self.deeds.extend(later.deeds);
        self.strays.extend(later.strays);
        self.secrets_to_forget.extend(later.secrets_to_forget);
        self.last_mailbox = self.last_mailbox.max(later.last_mailbox);
        self.last_message = self.last_message.max(later.last_message);
    }

    fn record(&self, message: MessageId) -> Option<&MessageRecord> {
        self.messages.get(&message)?.as_ref()
    }

    pub(super) fn record_account(&mut self, id: AccountId, record: Option<AccountRecord>) {
        self.accounts.insert(id, record);
    }

    pub(super) fn record_message(&mut self, id: MessageId, record: Option<MessageRecord>) {
        self.messages.insert(id, record);
    }

    pub(super) fn record_last_mailbox(&mut self, id: MailboxId) {
        self.last_mailbox = Some(id);
    }

    pub(super) fn record_last_message(&mut self, id: MessageId) {
        self.last_message = Some(id);
    }

    pub(super) fn record_outbox(&mut self, id: OutboxId, record: Option<OutboxRecord>) {
        self.outbox.insert(id, record);
    }

    pub(super) fn record_body(&mut self, id: MessageId, body: Option<Body>) {
        self.bodies.insert(id, body);
    }

    pub(super) fn record_file(&mut self, file: FileKey, data: Arc<[u8]>) {
        self.files.insert(file, data);
    }

    pub(super) fn record_progress(&mut self, scope: ScopeKey, progress: Option<Progress>) {
        self.progress.insert(scope, progress);
    }

    pub(super) fn record_doom(&mut self, doom: NameKey, deletion: Option<Deletion>) {
        self.doomed.insert(doom, deletion);
    }

    pub(super) fn record_deed(&mut self, id: DeedId, deed: Option<Deed>) {
        self.deeds.insert(id, deed);
    }

    pub(super) fn record_stray(&mut self, stray: DraftKey, since: Option<Timestamp>) {
        self.strays.insert(stray, since);
    }

    pub(super) fn record_secret(&mut self, account: AccountId, listed: bool) {
        self.secrets_to_forget.insert(account, listed);
    }
}

#[cfg(test)]
mod tests;
