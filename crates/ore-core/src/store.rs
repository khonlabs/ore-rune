use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;

use foldhash::{HashMap, HashSet};
use jiff::Timestamp;

use crate::{
    Account, AccountId, Discarded, Draft, DraftId, Leftover, Mailbox, MailboxId, MailboxRole, Message, MessageId,
    NewMessage, OutboxId, Placement, Queued, RemoteMailboxId, RemoteRef, Scope, SentCopy, ThreadId, Unsendable, Went,
};

mod accounts;
mod alike;
mod apply;
mod contents;
mod conversations;
mod copies;
mod deeds;
mod doubt;
mod drafts;
mod filtering;
mod importance;
mod index;
mod journal;
mod labels;
mod leftovers;
mod listing;
mod lost;
mod moving;
mod muting;
mod outbox;
mod people;
mod renaming;
mod requests;
mod saving;
mod scheduled;
mod search;
mod servers;
mod snoozing;
mod sorting;
mod sought;
mod standing_in;
mod strays;
mod succession;
mod sync;
mod threading;
mod thrown_away;
mod uploads;

#[cfg(test)]
mod tests;

pub use accounts::PendingWork;
pub use apply::Undo;
pub use conversations::{Gathered, Gathering};
pub use deeds::{Deed, DeedId};
pub use filtering::Filtered;
pub use journal::{AccountRecord, Changes};
pub use moving::Seen;
pub use saving::{Saved, SavedMessage};
pub use sorting::TabCounts;
pub use sought::SoughtDeletion;
pub use threading::normalize_message_id;

use alike::Alike;
use deeds::Deeds;
use drafts::Kept;
use index::{Index, Listing, Shelf};
use journal::Journal;
use servers::Servers;
use threading::{Named, Threads, read_out_of};
pub(crate) use threading::{bare_message_id, same_message_id};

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
    /// A move was asked into a mailbox with a part of its own, not a folder or label of the
    /// person's: Trash, Junk, Archive and the Inbox are gone to by the action of that name, and
    /// Drafts, Sent and Important by none.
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
/// Every mailbox keeps its messages newest first and knows what of them is unread, however long it
/// is. [`MailStore::revision`] moves on every change, so a view can keep what it derives, and
/// [`MailStore::listing_revision`] on those to which mail a list shows, so a list outlives mail read
/// in it.
#[derive(Clone, Debug, Default)]
pub struct MailStore {
    accounts: Vec<Account>,
    /// In sidebar order: by account, then role, then path.
    mailboxes: Vec<Mailbox>,
    /// Shared with whatever is saving it, and changed as a copy of it while it is.
    messages: HashMap<MessageId, Arc<Message>>,
    /// The people many of them name, each kept once.
    alike: Alike,
    /// The drafts written here, by the message each is filed as.
    drafts: HashMap<MessageId, Draft>,
    /// The messages sent and not yet gone, oldest first.
    outbox: BTreeMap<OutboxId, Queued>,
    /// What the person had done to the drafts sent since Ore opened, beyond what they say: each is so again
    /// once it is put back in Drafts.
    sent_kept: HashMap<DraftId, Kept>,
    /// Those of them that were there as Ore opened.
    reopened: HashSet<OutboxId>,
    /// The message each account's server was asked about, and has yet to answer for, though it may have
    /// left the outbox meanwhile.
    awaited: BTreeMap<AccountId, OutboxId>,
    /// The messages that went since the window last took them, in the order they did.
    went: Vec<Went>,
    /// The messages gone whose copy for Sent Ore is yet to file on their server, oldest first.
    sent_copies: BTreeMap<OutboxId, SentCopy>,
    /// What messages gone from the outbox may have left among the drafts on their servers, oldest
    /// first.
    leftovers: BTreeMap<OutboxId, Leftover>,
    /// The stand-ins an earlier run left, each until its server's copy has surely come.
    stand_ins_left: BTreeSet<MessageId>,
    /// The message each one that gave way to another goes on as ([`goes_on_as`](Self::goes_on_as)).
    successors: HashMap<MessageId, MessageId>,
    /// Each synced message's copy on its server, and how far each server has been read.
    servers: Servers,
    /// The accounts not here whose secret the system's credential store may still keep.
    secrets_to_forget: BTreeSet<AccountId>,
    /// When each snoozed message comes back to its inbox.
    snoozes: BTreeMap<MessageId, Timestamp>,
    /// The messages muted with their conversations.
    mutes: BTreeSet<MessageId>,
    /// What was done to conversations whole, to be done to what of them Ore lacks.
    deeds: Deeds,
    index: Index,
    threads: Threads,
    journal: Journal,
    /// The last id a mailbox was given, whether it is still here or not: none is given twice, as
    /// a filter that files mail under a label may outlast the label, and must never name another.
    last_mailbox: u64,
    /// The last id a message was given, whether it is still here or not: none is given twice, as
    /// what names a message outside the store (a chat that read it, a notification that tells of
    /// it) may outlast it, and must never name another.
    last_message: u64,
    next_queued: u64,
    revision: u64,
    /// How many of the changes [`revision`](Self::revision) counts only marked mail, where it is.
    marks: u64,
    /// Moves with [`revision`](Self::revision) when what search reads in bodies changes.
    text_revision: u64,
}

impl MailStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// The message that came here last: whatever comes from now on has an id after its.
    pub fn last_in(&self) -> MessageId {
        MessageId(self.last_message)
    }

    /// The messages that came here after `last` and are here still, in the order they came.
    pub fn came_after(&self, last: MessageId) -> impl Iterator<Item = &Message> {
        (last.0 + 1..=self.last_message).filter_map(|id| self.message(MessageId(id)))
    }

    /// Stores a message that arrived, filing it and putting it in its conversation.
    pub fn ingest(&mut self, new: NewMessage) -> Result<MessageId, StoreError> {
        let id = MessageId(self.last_message + 1);
        self.insert(id, new)?;
        Ok(id)
    }

    /// Stores `new` as message `id`, filing it and putting it in its conversation.
    fn insert(&mut self, id: MessageId, new: NewMessage) -> Result<(), StoreError> {
        self.check(&new)?;
        self.insert_checked(id, new);
        Ok(())
    }

    /// Refuses a message of an account that isn't here, or filed where it can't be.
    fn check(&self, new: &NewMessage) -> Result<(), StoreError> {
        if self.account(new.account).is_none() {
            return Err(StoreError::UnknownAccount(new.account));
        }
        self.check_filing(new.account, &new.mailboxes)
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
        self.take_in(id, new);
        self.reindex(id);
        self.journal.messages.insert(id);
        self.revision += 1;
        self.text_revision += 1;
    }

    /// Keeps `new` as message `id`, in its conversation and in no list yet.
    fn take_in(&mut self, id: MessageId, mut new: NewMessage) {
        new.message_id = message_id(new.message_id);
        new.in_reply_to = message_id(new.in_reply_to);
        self.threads.share_names(&mut new);
        self.alike.share(&mut new);
        new.attachments.shrink_to_fit();
        let mailboxes = self.alike.filing(&filing(new.mailboxes));
        self.last_message = self.last_message.max(id.0);
        let trusted = !mailboxes.iter().any(|m| self.discarded_in(*m) == Some(Discarded::Junk));
        let mut message = Message {
            id,
            account: new.account,
            thread: ThreadId::default(),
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
            message_id: new.message_id,
            in_reply_to: new.in_reply_to,
            references: new.references,
            thread_hint: new.thread_hint,
            size: new.size,
            list_id: new.list_id,
            attachments: new.attachments,
            category: new.category,
        };
        message.thread = self.join_conversation(id, Named::from(&message), trusted);
        self.messages.insert(id, Arc::new(message));
    }

    /// Puts message `id` in its conversation, and gives that. Mail of the conversations it joined
    /// together is of that one now, and counted so where it is unread.
    fn join_conversation(&mut self, id: MessageId, named: Named<'_>, trusted: bool) -> ThreadId {
        let joined = self.threads.join(id, named, trusted);
        for moved in joined.moved {
            let Some(message) = self.messages.get(&moved) else { continue };
            let shelves = self.shelves_of(message);
            self.index.remove(message, &shelves);
            if let Some(message) = self.messages.get_mut(&moved) {
                Arc::make_mut(message).thread = joined.thread;
                self.index.insert(message, &shelves);
            }
        }
        joined.thread
    }

    /// A number that moves on every change to what the store shows: equal revisions mean equal
    /// contents. What only its servers' copies, and what they are asked, hold changes no revision.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// A number that moves on every change to what `scope` lists, in which conversations and under which
    /// tabs, and not on mail only read or flagged there: what a list is put together from holds until
    /// the next. Flagged lists mail by its flag, so there every change counts.
    pub fn listing_revision(&self, scope: Scope) -> u64 {
        let by_flag = match scope {
            Scope::Flagged => true,
            Scope::Mailbox(id) => self.role(id) == Some(MailboxRole::Flagged),
            Scope::AllInboxes | Scope::AllSent | Scope::AllMail | Scope::Snoozed => false,
        };
        if by_flag { self.revision } else { self.revision - self.marks }
    }

    /// A number that moves when what search reads in place of a body changes: a message comes,
    /// its preview changes, or its body comes or is forgotten. What was found in bodies at one text
    /// revision holds until the next, whatever else changes (a message read, flagged or filed).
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
        self.messages.get(&id).map(|message| &**message)
    }

    /// What `scope` shows, newest first. Put together on each call, so a view keeps the answer for a
    /// [`listing_revision`](Self::listing_revision).
    pub fn messages_in(&self, scope: Scope) -> Vec<MessageId> {
        if scope == Scope::Snoozed { self.snoozed() } else { index::together(self.listings(scope)) }
    }

    /// Whether `scope` shows `message`.
    pub fn is_listed(&self, scope: Scope, message: &Message) -> bool {
        if scope == Scope::Snoozed {
            self.shows_snoozed(message)
        } else {
            self.listings(scope).any(|listing| listing.holds(message))
        }
    }

    /// How many messages `scope` shows.
    pub fn count(&self, scope: Scope) -> usize {
        if scope == Scope::Snoozed { self.snoozed().len() } else { self.listings(scope).map(Listing::count).sum() }
    }

    /// The lists `scope` shows together, no message in two of them: none for Snoozed, which lists
    /// mail by its snooze.
    fn listings(&self, scope: Scope) -> impl Iterator<Item = &Listing> {
        let each = |shelf: fn(AccountId) -> Shelf| self.accounts.iter().map(|account| shelf(account.id)).collect();
        let shelves: Vec<Shelf> = match scope {
            Scope::Mailbox(id) => self.mailbox(id).map(shelf).into_iter().collect(),
            Scope::AllInboxes => self.with_role(MailboxRole::Inbox).map(shelf).collect(),
            Scope::AllSent => self.with_role(MailboxRole::Sent).map(shelf).collect(),
            Scope::AllMail => each(Shelf::Kept),
            Scope::Flagged => each(Shelf::Flagged),
            Scope::Snoozed => Vec::new(),
        };
        shelves.into_iter().filter_map(|shelf| self.index.get(shelf))
    }

    /// What any of `mailboxes` shows, newest first.
    fn in_any_of<'a>(&self, mailboxes: impl Iterator<Item = &'a Mailbox>) -> Vec<MessageId> {
        index::together(mailboxes.filter_map(|mailbox| self.index.get(shelf(mailbox))))
    }

    /// Every account's mailboxes with `role`.
    fn with_role(&self, role: MailboxRole) -> impl Iterator<Item = &Mailbox> {
        self.mailboxes.iter().filter(move |mailbox| mailbox.role == role)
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
        if scope == Scope::Snoozed {
            return self.unread_snoozed().count();
        }
        self.listings(scope).map(Listing::unread_count).sum()
    }

    /// How many conversations have unread mail that `scope` shows, as Gmail counts them while it
    /// lists mail by conversation.
    pub fn unread_conversations(&self, scope: Scope) -> usize {
        if scope == Scope::Snoozed {
            return self.unread_snoozed().map(|message| message.thread).collect::<BTreeSet<_>>().len();
        }
        // A conversation is of one account, so each list's are apart from the others'.
        self.listings(scope).map(Listing::unread_conversations).sum()
    }

    /// The messages of `thread`, in no particular order.
    pub fn thread_members(&self, thread: ThreadId) -> &[MessageId] {
        self.threads.members(thread)
    }

    /// Whether `message` is in its account's Trash or Junk, or in a folder thrown away there.
    pub fn is_discarded(&self, message: &Message) -> bool {
        message.mailboxes.iter().any(|m| self.discarded_in(*m).is_some())
    }

    /// Whether `message` is in its account's Junk, or in a folder there, whatever else it is filed in.
    pub fn is_junk(&self, message: &Message) -> bool {
        message.mailboxes.iter().any(|m| self.discarded_in(*m) == Some(Discarded::Junk))
    }

    /// Whether `message` is in its account's Sent, whatever else it is filed in.
    pub fn is_sent(&self, message: &Message) -> bool {
        message.mailboxes.iter().any(|m| self.role(*m) == Some(MailboxRole::Sent))
    }

    /// Where `message` lies, thrown away: in Trash or in Junk; `None` while it is kept. Mail in
    /// both, as labels allow, counts as in Trash, the further of the two.
    pub fn discarded(&self, message: &Message) -> Option<Discarded> {
        let lies = |place: &Discarded| message.mailboxes.iter().any(|m| self.discarded_in(*m) == Some(*place));
        [Discarded::Trash, Discarded::Junk].into_iter().find(lies)
    }

    /// Where mail filed in `mailbox` lies thrown away; none where it is kept.
    fn discarded_in(&self, mailbox: MailboxId) -> Option<Discarded> {
        self.mailbox(mailbox).and_then(Mailbox::discarded)
    }

    fn role(&self, mailbox: MailboxId) -> Option<MailboxRole> {
        self.mailbox(mailbox).map(|m| m.role)
    }

    /// Every message, Trash and Junk included, newest first.
    fn everything(&self) -> Vec<MessageId> {
        let kept = self.listings(Scope::AllMail);
        let discarded = self.mailboxes.iter().filter(|mailbox| mailbox.discarded().is_some());
        index::together(kept.chain(discarded.filter_map(|mailbox| self.index.get(shelf(mailbox)))))
    }

    /// The lists `message` shows in.
    fn shelves_of(&self, message: &Message) -> Vec<Shelf> {
        let filed = message.mailboxes.iter().copied();
        let mut shelves: Vec<Shelf> =
            filed.clone().filter(|id| self.discarded_in(*id).is_some()).map(Shelf::Mailbox).collect();
        if shelves.is_empty() {
            shelves.extend(filed.map(Shelf::Mailbox));
            shelves.push(Shelf::Kept(message.account));
            shelves.extend(message.is_flagged().then_some(Shelf::Flagged(message.account)));
        }
        shelves
    }

    /// Changes message `id` as `change` does, and lists it as it is then. Out of Junk, it is taken at
    /// its word on what it answers, and joins the conversation it says it belongs to.
    fn change(&mut self, id: MessageId, change: impl FnOnce(&mut Message)) {
        // Out of the store while it changes, for that to be asked about it.
        let Some(mut message) = self.messages.remove(&id) else { return };
        self.index.remove(&message, &self.shelves_of(&message));
        let was_junk = self.is_junk(&message);
        let changed = Arc::make_mut(&mut message);
        change(changed);
        if was_junk && !self.is_junk(changed) {
            self.threads.leave(changed);
            changed.thread = self.join_conversation(id, Named::from(&*changed), true);
        }
        self.index.insert(&message, &self.shelves_of(&message));
        self.messages.insert(id, message);
        self.journal.messages.insert(id);
        self.revision += 1;
    }

    /// Shows message `id` filed and flagged as `placement` says.
    fn show_as(&mut self, id: MessageId, placement: Placement) {
        let Some(message) = self.messages.get(&id) else { return };
        let Placement { mailboxes, flags } = placement;
        self.marks += u64::from(*message.mailboxes == *mailboxes);
        let mailboxes = self.alike.filing(&mailboxes);
        self.change(id, |message| {
            message.mailboxes = mailboxes;
            message.flags = flags;
        });
    }

    /// Forgets `id` entirely: its filing, conversation, body, draft and copy on its server.
    fn remove(&mut self, id: MessageId) {
        self.unindex(id);
        self.forget(id);
    }

    /// Takes `id` out of every list it shows in, as its mailboxes' roles now place it.
    fn unindex(&mut self, id: MessageId) {
        let Some(message) = self.messages.get(&id) else { return };
        self.index.remove(message, &self.shelves_of(message));
    }

    /// Puts `id` in every list it shows in, as its mailboxes' roles now place it.
    fn reindex(&mut self, id: MessageId) {
        let Some(message) = self.messages.get(&id) else { return };
        self.index.insert(message, &self.shelves_of(message));
    }

    /// Puts every message in every list it shows in, all at once: they come out smaller than lists that
    /// grew by one message after another.
    fn index_all(&mut self) {
        let shelved = |message| self.shelves_of(message).into_iter().map(move |shelf| (shelf, message));
        self.index = Index::of(self.messages.values().map(|message| &**message).flat_map(shelved));
    }

    /// [`remove`](Self::remove), for a message already out of every list.
    fn forget(&mut self, id: MessageId) {
        let Some(message) = self.messages.remove(&id) else { return };
        self.threads.leave(&message);
        self.drafts.remove(&id);
        self.snoozes.remove(&id);
        self.pass_mute_on(&message);
        self.servers.forget(message.account, id);
        self.journal.messages.insert(id);
        self.journal.bodies.remove(&id);
        self.revision += 1;
    }
}

/// The list a mailbox shows: what is filed in it, or, where its contents follow from the rest of its
/// account, that.
fn shelf(mailbox: &Mailbox) -> Shelf {
    match mailbox.role {
        MailboxRole::AllMail => Shelf::Kept(mailbox.account),
        MailboxRole::Flagged => Shelf::Flagged(mailbox.account),
        _ => Shelf::Mailbox(mailbox.id),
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
fn message_id(raw: Option<Arc<str>>) -> Option<Arc<str>> {
    raw.map(|raw| read_out_of(&raw, bare_message_id(&raw))).filter(|id| !id.is_empty())
}
