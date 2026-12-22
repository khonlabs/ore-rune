use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;
use std::sync::Arc;

use jiff::Timestamp;

use crate::{
    Account, AccountId, Attachment, Attachments, Body, Deletion, Discarded, Draft, DraftId, Labeled, Mailbox,
    MailboxId, MailboxRole, Message, MessageId, NewMessage, Organization, OutboxId, Progress, Queued, RemoteMailboxId,
    RemoteRef, Request, Scope, SentCopy, ServerCopy, SyncScope, ThreadId, Unsendable, Upload,
};

mod accounts;
mod apply;
mod conversations;
mod copies;
mod doubt;
mod drafts;
mod filtering;
mod importance;
mod index;
mod journal;
mod listing;
mod lost;
mod moving;
mod muting;
mod outbox;
mod people;
mod renaming;
mod requests;
mod scheduled;
mod search;
mod servers;
mod snoozing;
mod sorting;
mod standing_in;
mod strays;
mod succession;
mod sync;
mod threading;
mod uploads;

#[cfg(test)]
mod tests;

pub use accounts::PendingWork;
pub use apply::Undo;
pub use conversations::{Gathered, Gathering};
pub use journal::{AccountRecord, Changes};
pub use moving::Seen;
pub use sorting::TabCounts;
pub use threading::{base_subject, normalize_message_id};

use index::Index;
use journal::{Journal, MessageRecord, OutboxRecord};
use servers::Servers;
pub(crate) use threading::same_message_id;
use threading::{Named, Threads, bare_message_id};

/// Why the store refused a change. The store is unchanged after an error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StoreError {
    DuplicateAccount(AccountId),
    DuplicateMailbox(MailboxId),
    /// A saved store named one message twice.
    DuplicateMessage(MessageId),
    /// A saved store named one message in the outbox twice.
    DuplicateQueued(OutboxId),
    UnknownAccount(AccountId),
    UnknownMailbox(MailboxId),
    UnknownMessage(MessageId),
    /// The message has no attachment with this part.
    UnknownPart {
        message: MessageId,
        part: String,
    },
    /// The account has no mailbox for what was asked (archiving where there is no Archive).
    NoMailboxWithRole {
        account: AccountId,
        role: MailboxRole,
    },
    /// A message can only be filed in its own account's mailboxes.
    OtherAccount {
        mailbox: MailboxId,
        message: MessageId,
    },
    /// Nothing is filed in All Mail or Flagged: their contents follow from the rest.
    Derived(MailboxId),
    /// A move was asked into a mailbox mail doesn't move into: Drafts, Sent, Important.
    NotMovedInto {
        mailbox: MailboxId,
        role: MailboxRole,
    },
    /// Labels were asked of an account whose mail lives in folders.
    NoLabels(AccountId),
    /// A message was sent that can't go as it is.
    Unsendable(Unsendable),
    /// A server's list named one mailbox twice.
    DuplicateRemoteMailbox {
        account: AccountId,
        mailbox: RemoteMailboxId,
    },
    /// A change named a mailbox the account's server hasn't listed: list them again.
    UnknownRemoteMailbox {
        account: AccountId,
        mailbox: RemoteMailboxId,
    },
    /// A saved store gave two messages one name on their server.
    DuplicateRemoteRef {
        account: AccountId,
        reference: RemoteRef,
    },
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DuplicateAccount(id) => write!(f, "account {} was added twice", id.0),
            Self::DuplicateMailbox(id) => write!(f, "mailbox {} was added twice", id.0),
            Self::DuplicateMessage(id) => write!(f, "message {} was saved twice", id.0),
            Self::DuplicateQueued(id) => write!(f, "message {} was saved twice in the outbox", id.0),
            Self::UnknownAccount(id) => write!(f, "there is no account {}", id.0),
            Self::UnknownMailbox(id) => write!(f, "there is no mailbox {}", id.0),
            Self::UnknownMessage(id) => write!(f, "message {} is gone", id.0),
            Self::UnknownPart { part, .. } => write!(f, "the message has no part {part}"),
            Self::NoMailboxWithRole { role, .. } => write!(f, "this account has no {} mailbox", role.title()),
            Self::OtherAccount { .. } => write!(f, "a message can only move within its own account"),
            Self::Derived(_) => write!(f, "nothing can be moved into a mailbox that collects mail by itself"),
            Self::NotMovedInto { role, .. } => write!(f, "mail can’t be moved into {}", role.title()),
            Self::NoLabels(_) => write!(f, "this account uses folders, not labels"),
            Self::Unsendable(Unsendable::NotFrom(email)) => write!(f, "this account no longer sends from {email}"),
            Self::Unsendable(Unsendable::NoRecipients) => write!(f, "the message goes to no one"),
            Self::Unsendable(Unsendable::Unreadable(entries)) => {
                write!(f, "the message goes to what names no address: {}", entries.join(", "))
            }
            Self::DuplicateRemoteMailbox { mailbox, .. } => write!(f, "the server listed mailbox {mailbox} twice"),
            Self::UnknownRemoteMailbox { mailbox, .. } => {
                write!(f, "the server named mailbox {mailbox}, which it hasn’t listed")
            }
            Self::DuplicateRemoteRef { reference, .. } => write!(f, "two messages were saved as {reference}"),
        }
    }
}

impl std::error::Error for StoreError {}

/// The local copy of every account, mailbox and message: the only place the UI reads mail from,
/// and the only thing that changes it. Bodies are kept apart, by whatever saves the store: the
/// store passes each on as it comes ([`MailStore::take_changes`]). What each account's server
/// holds reaches it as change sets ([`MailStore::apply_changes`]), and what changes here reaches
/// the server as requests ([`MailStore::claim`]).
///
/// Every mailbox keeps its messages newest first, so a list asks for a slice and finds a row by
/// id in O(1), however long the mailbox. [`MailStore::revision`] moves on every change, so a view
/// can cache what it derives.
#[derive(Clone, Debug, Default)]
pub struct MailStore {
    accounts: Vec<Account>,
    /// In sidebar order: by account, then role, then path.
    mailboxes: Vec<Mailbox>,
    messages: HashMap<MessageId, Message>,
    /// The drafts written here, by the message each is filed as.
    drafts: HashMap<MessageId, Draft>,
    /// The messages sent and not yet gone, oldest first.
    outbox: BTreeMap<OutboxId, Queued>,
    /// The messages gone whose copy for Sent Ore is yet to file on their server, oldest first.
    sent_copies: BTreeMap<OutboxId, SentCopy>,
    /// The stand-ins an earlier run left, each until its server's copy has surely come.
    stand_ins_left: BTreeSet<MessageId>,
    /// Each synced message's copy on its server, and how far each server has been read.
    servers: Servers,
    /// The accounts not here whose secret the system's credential store may still keep.
    secrets_to_forget: BTreeSet<AccountId>,
    /// When each snoozed message comes back to its inbox.
    snoozes: BTreeMap<MessageId, Timestamp>,
    /// The messages muted with their conversations.
    mutes: BTreeSet<MessageId>,
    index: Index,
    threads: Threads,
    journal: Journal,
    next_mailbox: u64,
    /// The last id a message was given, whether it is still here or not: none is given twice, as
    /// what names a message outside the store (a chat that read it, a notification that tells of
    /// it) may outlast it, and must never name another.
    last_message: u64,
    next_queued: u64,
    revision: u64,
    /// Moves with [`revision`](Self::revision) when what search reads in bodies changes.
    text_revision: u64,
}

/// Everything a store keeps, as it was saved: what [`MailStore::restore`] builds one from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Saved {
    /// Each account with its mailboxes, the accounts in sidebar order.
    pub accounts: Vec<(Account, Vec<Mailbox>)>,
    /// Each message with the id it was given.
    pub messages: Vec<(MessageId, NewMessage)>,
    /// Each draft written here, with the message it is filed as.
    pub drafts: Vec<(MessageId, Draft)>,
    /// The messages sent and not yet gone, each as it stood when it was saved.
    pub outbox: Vec<Queued>,
    /// The messages gone whose copy for Sent was yet to be filed on their server.
    pub sent_copies: Vec<SentCopy>,
    /// Each synced message's copy on its server.
    pub servers: Vec<(MessageId, ServerCopy)>,
    /// How far each account's server has been read, scope by scope.
    pub progress: Vec<(AccountId, SyncScope, Progress)>,
    /// The change each synced message's server was being asked to make.
    pub requests: Vec<(MessageId, Request)>,
    /// When each synced message was last changed here beyond what its server had been asked.
    pub waiting: Vec<(MessageId, Timestamp)>,
    /// The messages deleted for good here that their servers may have still, by their names there.
    pub doomed: Vec<(AccountId, RemoteRef, Deletion)>,
    /// Where uploading each draft written here stood whose latest save its server lacked.
    pub uploads: Vec<(MessageId, Upload)>,
    /// The drafts an upload of may have left a copy on their account's server that no one here was
    /// told of, each with when the last went.
    pub strays: Vec<(AccountId, DraftId, Timestamp)>,
    /// The accounts not here whose secret the system's credential store was yet to forget.
    pub secrets_to_forget: Vec<AccountId>,
    /// When each snoozed message was to come back to its inbox.
    pub snoozes: Vec<(MessageId, Timestamp)>,
    /// The messages muted with their conversations.
    pub mutes: Vec<MessageId>,
    /// The last id a message was given, one gone since among them.
    pub last_message: Option<MessageId>,
}

impl MailStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// A store holding what was `saved`, its conversations and lists worked out again as each
    /// message first came, in the order they came. A message that was on its way out may have
    /// arrived, and waits for the person ([`Phase::reopened`](crate::Phase::reopened)); what a
    /// server was being asked is asked again ([`Stage::reopened`](crate::Stage::reopened)). Having come from where it was
    /// saved, none of it is a change to save, but for a draft that came with fewer files than it was
    /// saved with ([`list_files_left`](Self::list_files_left)).
    pub fn restore(saved: Saved) -> Result<Self, StoreError> {
        let mut store = Self::new();
        for (account, mailboxes) in saved.accounts {
            store.add_account(account, mailboxes)?;
        }
        let mut messages = saved.messages;
        messages.sort_by_key(|(id, _)| *id);
        for (id, message) in messages {
            if store.messages.contains_key(&id) {
                return Err(StoreError::DuplicateMessage(id));
            }
            store.insert(id, message)?;
        }
        for (id, draft) in saved.drafts {
            match store.messages.get(&id) {
                Some(message) if message.account == draft.account => store.drafts.insert(id, draft),
                _ => return Err(StoreError::UnknownMessage(id)),
            };
        }
        for queued in saved.outbox {
            store.restore_queued(queued)?;
        }
        for copy in saved.sent_copies {
            store.restore_sent_copy(copy)?;
        }
        for (id, copy) in saved.servers {
            store.restore_copy(id, copy)?;
        }
        for (account, scope, progress) in saved.progress {
            store.restore_progress(account, scope, progress)?;
        }
        for (id, request) in saved.requests {
            store.restore_request(id, request)?;
        }
        for (id, since) in saved.waiting {
            store.restore_waiting(id, since)?;
        }
        for (account, reference, deletion) in saved.doomed {
            store.restore_doom(account, reference, deletion)?;
        }
        for (id, upload) in saved.uploads {
            store.restore_upload(id, upload)?;
        }
        for (account, draft, since) in saved.strays {
            store.restore_stray(account, draft, since)?;
        }
        for id in saved.secrets_to_forget {
            store.list_secret_to_forget(id);
        }
        for (id, until) in saved.snoozes {
            store.restore_snooze(id, until)?;
        }
        for id in saved.mutes {
            store.restore_mute(id)?;
        }
        store.last_message = store.last_message.max(saved.last_message.map_or(0, |id| id.0));
        store.restore_stand_ins();
        store.journal = Journal::default();
        store.list_files_left();
        Ok(store)
    }

    /// Puts `other` in this store's place as a newer state of it: the revision moves on past
    /// both, so nothing derived from either is taken for current. Changes not yet taken from
    /// this store go with it.
    pub fn replace(&mut self, other: MailStore) {
        let revision = self.revision.max(other.revision) + 1;
        let text_revision = self.text_revision.max(other.text_revision) + 1;
        *self = other;
        self.revision = revision;
        self.text_revision = text_revision;
    }

    /// What changed since the changes were last taken, each record as it now stands, and the
    /// bodies and files that came meanwhile, for whatever saves the store.
    pub fn take_changes(&mut self) -> Changes {
        let journal = std::mem::take(&mut self.journal);
        let mut changes = Changes::default();
        for id in journal.accounts {
            let record = self.position(id).map(|position| AccountRecord {
                position,
                account: self.accounts[position].clone(),
                mailboxes: self.mailboxes_of(id).cloned().collect(),
            });
            changes.record_account(id, record);
        }
        if !journal.messages.is_empty() {
            changes.record_last_message(MessageId(self.last_message));
        }
        for id in journal.messages {
            let record = self.messages.get(&id).map(|message| MessageRecord {
                message: message.clone(),
                draft: self.drafts.get(&id).cloned(),
                server: self.servers.copy(id).cloned(),
                request: self.servers.requests.get(&id).cloned(),
                waiting: self.servers.waiting.get(&id).copied(),
                upload: self.servers.uploads.get(&id).cloned(),
                snoozed: self.snoozes.get(&id).copied(),
                muted: self.mutes.contains(&id),
            });
            changes.record_message(id, record);
        }
        for id in journal.outbox {
            let queued = self.outbox.get(&id).cloned().map(OutboxRecord::Queued);
            let record = queued.or_else(|| self.sent_copies.get(&id).cloned().map(OutboxRecord::Copy));
            changes.record_outbox(id, record);
        }
        for (id, body) in journal.bodies {
            if self.messages.contains_key(&id) {
                changes.record_body(id, body);
            }
        }
        for (file, data) in journal.files {
            if self.messages.contains_key(&file.0) {
                changes.record_file(file, data);
            }
        }
        for key in journal.progress {
            let progress = self.servers.progress(key.0, &key.1).cloned();
            changes.record_progress(key, progress);
        }
        for key in journal.doomed {
            let deletion = self.servers.doomed.get(&key).copied();
            changes.record_doom(key, deletion);
        }
        for key in journal.strays {
            let since = self.servers.strays.get(&key).map(|stray| stray.since());
            changes.record_stray(key, since);
        }
        for id in journal.secrets_to_forget {
            changes.record_secret(id, self.secrets_to_forget.contains(&id));
        }
        changes
    }

    /// The message that came here last: whatever comes from now on has an id after its.
    pub fn last_in(&self) -> MessageId {
        MessageId(self.last_message)
    }

    /// The messages that came here after `last` and are here still, in the order they came.
    pub fn came_after(&self, last: MessageId) -> impl Iterator<Item = &Message> {
        (last.0 + 1..=self.last_message).filter_map(|id| self.messages.get(&MessageId(id)))
    }

    /// Stores a message that arrived, filing it and putting it in its conversation.
    pub fn ingest(&mut self, new: NewMessage) -> Result<MessageId, StoreError> {
        let id = MessageId(self.last_message + 1);
        self.insert(id, new)?;
        Ok(id)
    }

    /// Stores `new` as message `id`, filing it and putting it in its conversation.
    fn insert(&mut self, id: MessageId, new: NewMessage) -> Result<(), StoreError> {
        if self.account(new.account).is_none() {
            return Err(StoreError::UnknownAccount(new.account));
        }
        self.check_filing(new.account, &new.mailboxes)?;
        self.insert_checked(id, new);
        Ok(())
    }

    /// Refuses mailboxes a message of `account` can't be filed in: another account's, or one
    /// whose contents follow from the rest.
    fn check_filing(&self, account: AccountId, mailboxes: &[MailboxId]) -> Result<(), StoreError> {
        for &id in mailboxes {
            let mailbox = self.mailbox(id).ok_or(StoreError::UnknownMailbox(id))?;
            if mailbox.account != account {
                return Err(StoreError::UnknownMailbox(id));
            }
            if mailbox.role.is_derived() {
                return Err(StoreError::Derived(id));
            }
        }
        Ok(())
    }

    /// [`insert`](Self::insert), once its account and mailboxes are known to take it.
    fn insert_checked(&mut self, id: MessageId, new: NewMessage) {
        let mailboxes = filing(new.mailboxes.clone());
        self.last_message = self.last_message.max(id.0);
        let trusted = !mailboxes.iter().any(|m| self.role(*m) == Some(MailboxRole::Junk));
        let thread = self.join_conversation(id, Named::from(&new), trusted);
        let message = Message {
            id,
            account: new.account,
            thread,
            mailboxes,
            from: new.from,
            to: new.to,
            cc: new.cc,
            bcc: new.bcc,
            reply_to: new.reply_to,
            subject: new.subject,
            preview: new.preview,
            received: new.received,
            flags: new.flags,
            message_id: message_id(new.message_id),
            in_reply_to: new.in_reply_to,
            references: new.references,
            thread_hint: new.thread_hint,
            size: new.size,
            list_id: new.list_id,
            attachments: new.attachments,
            category: new.category,
        };
        self.put(message);
    }

    /// Puts message `id` in its conversation, and gives that. Mail of the conversations it joined
    /// together is of that one now, and counted so where it is unread.
    fn join_conversation(&mut self, id: MessageId, named: Named<'_>, trusted: bool) -> ThreadId {
        let joined = self.threads.join(id, named, trusted);
        for moved in joined.moved {
            let Some(mut message) = self.messages.get(&moved).cloned() else { continue };
            let discarded = self.discarded_mailboxes(message.account);
            self.index.remove(&message, &discarded, &self.messages);
            message.thread = joined.thread;
            self.index.insert(&message, &discarded, &self.messages);
            self.messages.insert(moved, message);
        }
        joined.thread
    }

    /// Takes `body` as `message`'s content, passing it on to whatever keeps bodies, which the
    /// reader reads it from.
    pub fn set_body(&mut self, message: MessageId, body: Body) -> Result<(), StoreError> {
        if !self.messages.contains_key(&message) {
            return Err(StoreError::UnknownMessage(message));
        }
        self.journal.bodies.insert(message, body);
        self.revision += 1;
        self.text_revision += 1;
        Ok(())
    }

    /// Lists `message`'s files as it reads whole, `listed`, where its server didn't list them
    /// ([`Attachments::Unlisted`]): its files can then be kept, opened and saved. Files listed
    /// already stay as they are.
    pub fn list_files(&mut self, message: MessageId, listed: Vec<Attachment>) -> Result<(), StoreError> {
        let known = self.messages.get(&message).ok_or(StoreError::UnknownMessage(message))?;
        if let Attachments::Unlisted { .. } = known.attachments {
            let message = Message { attachments: Attachments::Listed(listed), ..known.clone() };
            self.put(message);
        }
        Ok(())
    }

    /// Takes `data` as the bytes of `message`'s file `part`, passing them on to whatever keeps
    /// files, which they are read from when the person opens or saves the file. The store keeps
    /// none itself, and shows nothing different for having them.
    pub fn set_file(&mut self, message: MessageId, part: &str, data: Arc<[u8]>) -> Result<(), StoreError> {
        self.attachment(message, part)?;
        self.journal.files.insert((message, part.to_owned()), data);
        Ok(())
    }

    /// `message`'s file or inline part `part`.
    pub fn attachment(&self, message: MessageId, part: &str) -> Result<&Attachment, StoreError> {
        let known = self.messages.get(&message).ok_or(StoreError::UnknownMessage(message))?;
        known
            .attachments
            .listed()
            .iter()
            .find(|attachment| attachment.part == part)
            .ok_or_else(|| StoreError::UnknownPart { message, part: part.to_owned() })
    }

    /// A number that moves on every change to what the store shows: equal revisions mean equal
    /// contents. What only its servers' copies, and what they are asked, hold changes no revision.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// A number that moves when what search reads in place of a body changes: a message comes,
    /// its preview changes, or its body comes. What was found in bodies at one text revision
    /// holds until the next, whatever else changes (a message read, flagged or filed).
    pub fn text_revision(&self) -> u64 {
        self.text_revision
    }

    pub fn accounts(&self) -> &[Account] {
        &self.accounts
    }

    pub fn account(&self, id: AccountId) -> Option<&Account> {
        self.accounts.iter().find(|a| a.id == id)
    }

    /// Every mailbox, in sidebar order.
    pub fn mailboxes(&self) -> &[Mailbox] {
        &self.mailboxes
    }

    pub fn mailbox(&self, id: MailboxId) -> Option<&Mailbox> {
        self.mailboxes.iter().find(|m| m.id == id)
    }

    /// `account`'s mailboxes, in sidebar order.
    pub fn mailboxes_of(&self, account: AccountId) -> impl Iterator<Item = &Mailbox> {
        self.mailboxes.iter().filter(move |m| m.account == account)
    }

    /// `account`'s first mailbox with `role`, in sidebar order.
    pub fn mailbox_with_role(&self, account: AccountId, role: MailboxRole) -> Option<&Mailbox> {
        self.mailboxes_of(account).find(|m| m.role == role)
    }

    pub fn message(&self, id: MessageId) -> Option<&Message> {
        self.messages.get(&id)
    }

    /// What `scope` shows, newest first. One filed mailbox lends its own list; the others are put
    /// together on each call, so a view keeps the answer for a [`revision`](Self::revision).
    pub fn messages_in(&self, scope: Scope) -> Cow<'_, [MessageId]> {
        match scope {
            Scope::Mailbox(id) => match self.mailbox(id) {
                Some(m) if m.role == MailboxRole::AllMail => Cow::Owned(self.index.kept(&self.messages, &[m.account])),
                Some(m) if m.role == MailboxRole::Flagged => Cow::Owned(self.flagged(&[m.account])),
                Some(_) => Cow::Borrowed(self.index.filed(id)),
                None => Cow::Borrowed(&[]),
            },
            Scope::AllInboxes => Cow::Owned(self.with_role(MailboxRole::Inbox)),
            Scope::AllSent => Cow::Owned(self.with_role(MailboxRole::Sent)),
            Scope::AllMail => Cow::Owned(self.index.kept(&self.messages, &self.account_ids())),
            Scope::Flagged => Cow::Owned(self.flagged(&self.account_ids())),
            Scope::Snoozed => Cow::Owned(self.snoozed()),
        }
    }

    /// What `scope` is called: a unified scope's name, or its mailbox's. Empty for a mailbox
    /// that is gone.
    pub fn title(&self, scope: Scope) -> &str {
        match scope {
            Scope::Mailbox(id) => self.mailbox(id).map_or("", Mailbox::title),
            unified => unified.unified_title().unwrap_or_default(),
        }
    }

    /// How many unread messages `scope` shows.
    pub fn unread_count(&self, scope: Scope) -> usize {
        match scope {
            Scope::Mailbox(id) => match self.role(id) {
                Some(role) if role.is_derived() => self.count_unread(&self.messages_in(scope)),
                Some(_) => self.index.unread(id),
                None => 0,
            },
            Scope::AllInboxes | Scope::AllSent => {
                let role = scope.unified_role();
                self.mailboxes.iter().filter(|m| Some(m.role) == role).map(|m| self.index.unread(m.id)).sum()
            }
            Scope::AllMail | Scope::Flagged | Scope::Snoozed => self.count_unread(&self.messages_in(scope)),
        }
    }

    /// How many conversations have unread mail that `scope` shows, as Gmail counts them while it
    /// lists mail by conversation.
    pub fn unread_conversations(&self, scope: Scope) -> usize {
        match scope {
            Scope::Mailbox(id) => match self.role(id) {
                Some(role) if role.is_derived() => self.count_unread_conversations(&self.messages_in(scope)),
                Some(_) => self.index.unread_conversations(id),
                None => 0,
            },
            // A conversation is of one account, so each inbox's are apart from the others'.
            Scope::AllInboxes | Scope::AllSent => {
                let role = scope.unified_role();
                let mailboxes = self.mailboxes.iter().filter(|m| Some(m.role) == role);
                mailboxes.map(|m| self.index.unread_conversations(m.id)).sum()
            }
            Scope::AllMail | Scope::Flagged | Scope::Snoozed => {
                self.count_unread_conversations(&self.messages_in(scope))
            }
        }
    }

    /// The messages of `thread`, in no particular order.
    pub fn thread_members(&self, thread: ThreadId) -> &[MessageId] {
        self.threads.members(thread)
    }

    /// Whether `message` is in its account's Trash or Junk.
    pub fn is_discarded(&self, message: &Message) -> bool {
        message.mailboxes.iter().any(|m| self.role(*m).is_some_and(MailboxRole::is_discarded))
    }

    /// Whether `message` is in its account's Junk, whatever else it is filed in.
    pub fn is_junk(&self, message: &Message) -> bool {
        message.mailboxes.iter().any(|m| self.role(*m) == Some(MailboxRole::Junk))
    }

    /// Whether `message` is in its account's Sent, whatever else it is filed in.
    pub fn is_sent(&self, message: &Message) -> bool {
        message.mailboxes.iter().any(|m| self.role(*m) == Some(MailboxRole::Sent))
    }

    /// Where `message` lies, thrown away: in Trash or in Junk; `None` while it is kept. Mail in
    /// both, as labels allow, counts as in Trash, the further of the two.
    pub fn discarded(&self, message: &Message) -> Option<Discarded> {
        let is_in = |role| message.mailboxes.iter().any(|m| self.role(*m) == Some(role));
        if is_in(MailboxRole::Trash) {
            Some(Discarded::Trash)
        } else if is_in(MailboxRole::Junk) {
            Some(Discarded::Junk)
        } else {
            None
        }
    }

    /// The labels the person made that `messages` can wear, in sidebar order, each with how many
    /// of them wear it: Gmail's Label as…. None when they are of more than one account, or of an
    /// account whose mail lives in folders.
    pub fn labels_for<'a>(&'a self, messages: &[&Message]) -> Vec<(&'a Mailbox, Labeled)> {
        let Some(account) = messages.first().map(|m| m.account) else { return Vec::new() };
        let labels = self.account(account).is_some_and(|a| a.organization == Organization::Labels);
        if !labels || messages.iter().any(|m| m.account != account) {
            return Vec::new();
        }
        self.mailboxes_of(account)
            .filter(|mailbox| mailbox.role == MailboxRole::Custom)
            .map(|mailbox| {
                let wearing = messages.iter().filter(|m| m.mailboxes.contains(&mailbox.id)).count();
                let labeled = match wearing {
                    0 => Labeled::No,
                    n if n == messages.len() => Labeled::Every,
                    _ => Labeled::Some,
                };
                (mailbox, labeled)
            })
            .collect()
    }

    /// The labels the person made that `message` wears, in sidebar order: none for mail that
    /// lives in folders, where where it is filed is where the list shows it.
    pub fn labels_of(&self, message: &Message) -> Vec<&Mailbox> {
        let labels = self.account(message.account).is_some_and(|a| a.organization == Organization::Labels);
        if !labels {
            return Vec::new();
        }
        self.mailboxes_of(message.account)
            .filter(|mailbox| mailbox.role == MailboxRole::Custom && message.mailboxes.contains(&mailbox.id))
            .collect()
    }

    fn role(&self, mailbox: MailboxId) -> Option<MailboxRole> {
        self.mailbox(mailbox).map(|m| m.role)
    }

    /// What every account's mailbox with `role` shows, newest first.
    fn with_role(&self, role: MailboxRole) -> Vec<MessageId> {
        let lists: Vec<Cow<'_, [MessageId]>> =
            self.mailboxes.iter().filter(|m| m.role == role).map(|m| self.messages_in(Scope::Mailbox(m.id))).collect();
        let lists: Vec<&[MessageId]> = lists.iter().map(AsRef::as_ref).collect();
        self.index.merge(&self.messages, &lists)
    }

    /// Every message, Trash and Junk included, newest first.
    fn everything(&self) -> Vec<MessageId> {
        let kept = self.index.kept(&self.messages, &self.account_ids());
        let mut lists: Vec<&[MessageId]> = vec![&kept];
        lists.extend(self.mailboxes.iter().filter(|m| m.role.is_discarded()).map(|m| self.index.filed(m.id)));
        let mut all = self.index.merge(&self.messages, &lists);
        // Mail in both Trash and Junk is listed by each; equal ids sort side by side.
        all.dedup();
        all
    }

    fn account_ids(&self) -> Vec<AccountId> {
        self.accounts.iter().map(|a| a.id).collect()
    }

    fn flagged(&self, accounts: &[AccountId]) -> Vec<MessageId> {
        let mut ids = self.index.kept(&self.messages, accounts);
        ids.retain(|id| self.messages.get(id).is_some_and(Message::is_flagged));
        ids
    }

    fn count_unread(&self, ids: &[MessageId]) -> usize {
        ids.iter().filter(|id| self.messages.get(id).is_some_and(|m| !m.is_read())).count()
    }

    fn count_unread_conversations(&self, ids: &[MessageId]) -> usize {
        let unread = ids.iter().filter_map(|id| self.messages.get(id)).filter(|m| !m.is_read());
        unread.map(|m| m.thread).collect::<std::collections::HashSet<_>>().len()
    }

    /// Stores `message`, replacing the one with its id, and files it. Out of Junk, it is taken at
    /// its word on what it answers, and joins the conversation it says it belongs to.
    fn put(&mut self, mut message: Message) {
        let discarded = self.discarded_mailboxes(message.account);
        let old = self.messages.remove(&message.id);
        if old.as_ref().is_none_or(|old| old.preview != message.preview) {
            self.text_revision += 1;
        }
        if let Some(old) = old {
            self.index.remove(&old, &discarded, &self.messages);
            if self.lies_in(&old, MailboxRole::Junk) && !self.lies_in(&message, MailboxRole::Junk) {
                self.threads.leave(&old);
                message.thread = self.join_conversation(message.id, Named::from(&message), true);
            }
        }
        self.index.insert(&message, &discarded, &self.messages);
        self.journal.messages.insert(message.id);
        self.messages.insert(message.id, message);
        self.revision += 1;
    }

    /// Forgets `id` entirely: its filing, conversation, body, draft and copy on its server.
    fn remove(&mut self, id: MessageId) {
        self.unindex(id);
        self.forget(id);
    }

    /// Takes `id` out of every list it shows in, as its mailboxes' roles now place it.
    fn unindex(&mut self, id: MessageId) {
        let Some(message) = self.messages.get(&id) else { return };
        let discarded = self.discarded_mailboxes(message.account);
        self.index.remove(message, &discarded, &self.messages);
    }

    /// Puts `id` in every list it shows in, as its mailboxes' roles now place it.
    fn reindex(&mut self, id: MessageId) {
        let Some(message) = self.messages.get(&id) else { return };
        let discarded = self.discarded_mailboxes(message.account);
        self.index.insert(message, &discarded, &self.messages);
    }

    /// [`remove`](Self::remove), for a message already out of every list.
    fn forget(&mut self, id: MessageId) {
        let Some(message) = self.messages.remove(&id) else { return };
        self.threads.leave(&message);
        self.drafts.remove(&id);
        self.snoozes.remove(&id);
        self.mutes.remove(&id);
        self.servers.forget(message.account, id);
        self.journal.messages.insert(id);
        self.journal.bodies.remove(&id);
        self.revision += 1;
    }

    fn discarded_mailboxes(&self, account: AccountId) -> Vec<MailboxId> {
        self.mailboxes_of(account).filter(|m| m.role.is_discarded()).map(|m| m.id).collect()
    }
}

/// Mailboxes as a message is filed in them: sorted, without repeats.
fn filing(mut mailboxes: Vec<MailboxId>) -> Vec<MailboxId> {
    mailboxes.sort_unstable();
    mailboxes.dedup();
    mailboxes
}

/// A `Message-ID` as the store keeps it: as its message wrote it, for an answer to name it so,
/// without angle brackets, and none for a blank one. Compared by [`same_message_id`].
fn message_id(raw: Option<String>) -> Option<String> {
    raw.map(|id| bare_message_id(&id).to_owned()).filter(|id| !id.is_empty())
}
