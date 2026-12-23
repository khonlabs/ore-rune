//! Where each message is filed, newest first, and each mailbox's unread count, of messages and of
//! conversations, kept up to date on every change so a list or a badge never scans a mailbox.

use std::cmp::{Ordering, Reverse};
use std::collections::HashMap;

use jiff::Timestamp;

use crate::{AccountId, MailboxId, Message, MessageId, ThreadId};

type Messages = HashMap<MessageId, Message>;

#[derive(Clone, Debug, Default)]
pub(super) struct Index {
    /// The messages each mailbox shows, newest first. Mail in Trash or Junk shows there only, not
    /// under the labels it still carries.
    filed: HashMap<MailboxId, Vec<MessageId>>,
    unread: HashMap<MailboxId, usize>,
    /// The conversations with unread mail in each mailbox, each with how many unread messages of
    /// it are there.
    unread_threads: HashMap<MailboxId, HashMap<ThreadId, usize>>,
    /// Each account's messages outside Trash and Junk, newest first: its All Mail.
    kept: HashMap<AccountId, Vec<MessageId>>,
}

impl Index {
    pub fn filed(&self, mailbox: MailboxId) -> &[MessageId] {
        self.filed.get(&mailbox).map_or(&[], Vec::as_slice)
    }

    pub fn unread(&self, mailbox: MailboxId) -> usize {
        self.unread.get(&mailbox).copied().unwrap_or(0)
    }

    /// How many conversations have unread mail in `mailbox`.
    pub fn unread_conversations(&self, mailbox: MailboxId) -> usize {
        self.unread_threads.get(&mailbox).map_or(0, HashMap::len)
    }

    /// `accounts`' messages outside Trash and Junk, newest first.
    pub fn kept(&self, messages: &Messages, accounts: &[AccountId]) -> Vec<MessageId> {
        let lists: Vec<&[MessageId]> =
            accounts.iter().map(|a| self.kept.get(a).map_or(&[][..], Vec::as_slice)).collect();
        self.merge(messages, &lists)
    }

    /// `account`'s messages outside Trash and Junk dated after `at`, newest first.
    pub fn kept_after<'a>(
        &'a self,
        messages: &'a Messages,
        account: AccountId,
        at: Timestamp,
    ) -> impl Iterator<Item = &'a Message> {
        let kept = self.kept.get(&account).into_iter().flatten();
        kept.filter_map(|id| messages.get(id)).take_while(move |message| message.received > at)
    }

    /// Lists that are each newest first, as one list newest first.
    pub fn merge(&self, messages: &Messages, lists: &[&[MessageId]]) -> Vec<MessageId> {
        let mut merged: Vec<MessageId> = Vec::new();
        for list in lists {
            merged = merge_two(messages, &merged, list);
        }
        merged
    }

    /// Files `message`. `discarded` are its account's Trash and Junk.
    pub fn insert(&mut self, message: &Message, discarded: &[MailboxId], messages: &Messages) {
        let (shown, kept) = placement(message, discarded);
        let key = order_key(message);
        for mailbox in shown {
            insert_sorted(self.filed.entry(mailbox).or_default(), message.id, key, messages);
            if !message.is_read() {
                *self.unread.entry(mailbox).or_default() += 1;
                *self.unread_threads.entry(mailbox).or_default().entry(message.thread).or_default() += 1;
            }
        }
        if kept {
            insert_sorted(self.kept.entry(message.account).or_default(), message.id, key, messages);
        }
    }

    /// Takes `message` out of everywhere [`insert`](Self::insert) filed it.
    pub fn remove(&mut self, message: &Message, discarded: &[MailboxId], messages: &Messages) {
        let (shown, kept) = placement(message, discarded);
        let key = order_key(message);
        for mailbox in shown {
            if let Some(ids) = self.filed.get_mut(&mailbox) {
                remove_sorted(ids, message.id, key, messages);
            }
            if !message.is_read() {
                if let Some(count) = self.unread.get_mut(&mailbox) {
                    *count = count.saturating_sub(1);
                }
                if let Some(threads) = self.unread_threads.get_mut(&mailbox)
                    && let Some(count) = threads.get_mut(&message.thread)
                {
                    *count = count.saturating_sub(1);
                    if *count == 0 {
                        threads.remove(&message.thread);
                    }
                }
            }
        }
        if kept && let Some(ids) = self.kept.get_mut(&message.account) {
            remove_sorted(ids, message.id, key, messages);
        }
    }

    /// Forgets `account` and its `mailboxes`, with everything filed in them: the account is gone.
    pub fn forget(&mut self, account: AccountId, mailboxes: &[MailboxId]) {
        for &mailbox in mailboxes {
            self.forget_mailbox(mailbox);
        }
        self.kept.remove(&account);
    }

    /// Forgets `mailbox`, with everything filed in it: the mailbox is gone.
    pub fn forget_mailbox(&mut self, mailbox: MailboxId) {
        self.filed.remove(&mailbox);
        self.unread.remove(&mailbox);
        self.unread_threads.remove(&mailbox);
    }
}

/// The mailboxes `message` shows in, and whether it counts as kept (outside Trash and Junk).
fn placement(message: &Message, discarded: &[MailboxId]) -> (Vec<MailboxId>, bool) {
    let in_discarded: Vec<MailboxId> = message.mailboxes.iter().copied().filter(|m| discarded.contains(m)).collect();
    if in_discarded.is_empty() { (message.mailboxes.clone(), true) } else { (in_discarded, false) }
}

/// Newest first; equal times put the higher id first, so order never depends on arrival.
pub(super) type OrderKey = (Reverse<Timestamp>, Reverse<MessageId>);

pub(super) fn order_key(message: &Message) -> OrderKey {
    (Reverse(message.received), Reverse(message.id))
}

fn key_of(messages: &Messages, id: MessageId) -> Option<OrderKey> {
    messages.get(&id).map(order_key)
}

fn compare(messages: &Messages, probe: MessageId, key: OrderKey) -> Ordering {
    // Every filed id is stored; one that isn't sorts last rather than breaking the search.
    key_of(messages, probe).map_or(Ordering::Greater, |k| k.cmp(&key))
}

fn insert_sorted(ids: &mut Vec<MessageId>, id: MessageId, key: OrderKey, messages: &Messages) {
    let at = ids.binary_search_by(|probe| compare(messages, *probe, key)).unwrap_or_else(|at| at);
    ids.insert(at, id);
}

fn remove_sorted(ids: &mut Vec<MessageId>, id: MessageId, key: OrderKey, messages: &Messages) {
    match ids.binary_search_by(|probe| if *probe == id { Ordering::Equal } else { compare(messages, *probe, key) }) {
        Ok(at) => {
            ids.remove(at);
        }
        // A list out of order would be a bug elsewhere; still never leave a stale id behind.
        Err(_) => ids.retain(|m| *m != id),
    }
}

fn merge_two(messages: &Messages, a: &[MessageId], b: &[MessageId]) -> Vec<MessageId> {
    if a.is_empty() {
        return b.to_vec();
    }
    let mut out = Vec::with_capacity(a.len() + b.len());
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        if key_of(messages, a[i]) <= key_of(messages, b[j]) {
            out.push(a[i]);
            i += 1;
        } else {
            out.push(b[j]);
            j += 1;
        }
    }
    out.extend_from_slice(&a[i..]);
    out.extend_from_slice(&b[j..]);
    out
}
