//! The lists mail shows in, each newest first and with what of it is unread, kept up to date on every
//! change: a list or a badge never looks through the mail there is.

use std::cmp::Reverse;
use std::collections::BTreeSet;

use foldhash::HashMap;
use jiff::Timestamp;

use crate::{AccountId, MailboxId, Message, MessageId, ThreadId};

/// A list mail of one account shows in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Shelf {
    /// What a mailbox shows. Mail in Trash or Junk shows there only, not under the labels it still
    /// carries.
    Mailbox(MailboxId),
    /// An account's mail outside Trash and Junk: its All Mail.
    Kept(AccountId),
    /// What is flagged of that.
    Flagged(AccountId),
}

/// Newest first; equal times put the higher id first, so order never depends on arrival.
pub(super) type OrderKey = (Reverse<Timestamp>, Reverse<MessageId>);

pub(super) fn order_key(message: &Message) -> OrderKey {
    (Reverse(message.received), Reverse(message.id))
}

/// What a shelf holds.
#[derive(Clone, Debug, Default)]
pub(super) struct Listing {
    messages: BTreeSet<OrderKey>,
    /// The unread ones, by the conversation each is of.
    unread: HashMap<ThreadId, Vec<MessageId>>,
    unread_count: usize,
}

impl Listing {
    pub fn count(&self) -> usize {
        self.messages.len()
    }

    pub fn unread_count(&self) -> usize {
        self.unread_count
    }

    /// How many conversations have unread mail here.
    pub fn unread_conversations(&self) -> usize {
        self.unread.len()
    }

    /// The unread messages, a conversation at a time.
    pub fn unread(&self) -> impl Iterator<Item = &[MessageId]> {
        self.unread.values().map(Vec::as_slice)
    }

    pub fn holds(&self, message: &Message) -> bool {
        self.messages.contains(&order_key(message))
    }

    /// The messages dated after `at`, newest first.
    pub fn after(&self, at: Timestamp) -> impl Iterator<Item = MessageId> {
        self.messages.iter().take_while(move |(received, _)| received.0 > at).map(|(_, id)| id.0)
    }

    fn of(messages: &[&Message]) -> Self {
        let keys = messages.iter().map(|message| order_key(message)).collect();
        let mut listing = Self { messages: keys, ..Self::default() };
        messages.iter().for_each(|message| listing.count_unread(message));
        listing
    }

    fn insert(&mut self, message: &Message) {
        if self.messages.insert(order_key(message)) {
            self.count_unread(message);
        }
    }

    /// Counts `message`, put here, among the unread where it is.
    fn count_unread(&mut self, message: &Message) {
        if !message.is_read() {
            self.unread.entry(message.thread).or_default().push(message.id);
            self.unread_count += 1;
        }
    }

    fn remove(&mut self, message: &Message) {
        if self.messages.remove(&order_key(message))
            && let Some(unread) = self.unread.get_mut(&message.thread).filter(|_| !message.is_read())
        {
            unread.retain(|id| *id != message.id);
            self.unread_count -= 1;
            if unread.is_empty() {
                self.unread.remove(&message.thread);
            }
        }
    }
}

/// What `listings` hold together, newest first, each message once.
pub(super) fn together<'a>(listings: impl IntoIterator<Item = &'a Listing>) -> Vec<MessageId> {
    let mut keys: Vec<OrderKey> = listings.into_iter().flat_map(|listing| listing.messages.iter().copied()).collect();
    // Each listing is in order already, and a stable sort only merges runs that are.
    keys.sort();
    keys.dedup();
    keys.into_iter().map(|(_, id)| id.0).collect()
}

#[derive(Clone, Debug, Default)]
pub(super) struct Index(HashMap<Shelf, Listing>);

impl Index {
    /// Every message of `shelved` on its shelf, each there once.
    pub fn of<'a>(shelved: impl Iterator<Item = (Shelf, &'a Message)>) -> Self {
        let mut shelves: HashMap<Shelf, Vec<&Message>> = HashMap::default();
        shelved.for_each(|(shelf, message)| shelves.entry(shelf).or_default().push(message));
        Self(shelves.into_iter().map(|(shelf, messages)| (shelf, Listing::of(&messages))).collect())
    }

    /// What `shelf` holds; none while it holds nothing.
    pub fn get(&self, shelf: Shelf) -> Option<&Listing> {
        self.0.get(&shelf)
    }

    /// Puts `message` on each of `shelves`.
    pub fn insert(&mut self, message: &Message, shelves: &[Shelf]) {
        for shelf in shelves {
            self.0.entry(*shelf).or_default().insert(message);
        }
    }

    /// Takes `message`, as it was put there, off each of `shelves`.
    pub fn remove(&mut self, message: &Message, shelves: &[Shelf]) {
        for shelf in shelves {
            if let Some(listing) = self.0.get_mut(shelf) {
                listing.remove(message);
            }
        }
    }

    /// Forgets `shelf` and all on it: its mailbox, or its account, is gone.
    pub fn forget(&mut self, shelf: Shelf) {
        self.0.remove(&shelf);
    }
}
