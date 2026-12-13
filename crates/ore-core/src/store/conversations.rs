//! The message list by conversation, as Gmail lists mail: one row a conversation, by its newest
//! message the list shows. What is done to the row is done to every message of its conversation
//! the list shows ([`Gathering`]), so archiving a conversation in the Inbox takes what is in the
//! Inbox out of it and leaves the person's own replies in Sent where they are; the reader takes a
//! mark, Trash and leaving the Inbox to the rest of the conversation too. What the row says
//! of it, and what opening it reads, is the whole conversation where it lies
//! ([`MailStore::conversation_at`]).

use std::collections::{HashMap, HashSet};
use std::ops::Deref;

use crate::{Account, MailStore, MessageId, ThreadId};

/// What a list shows, as rows: one a message, or one a conversation, each row standing for the
/// messages of its conversation the list shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Gathering {
    /// The rows, in the list's order.
    rows: Vec<MessageId>,
    /// The messages each row stands for, oldest first, by the row's place in `rows`. Empty while
    /// each row is a message.
    members: Vec<Vec<MessageId>>,
    /// The row each listed message lies under, by its place in `rows`.
    under: HashMap<MessageId, usize>,
    /// The row each conversation listed lies under, by its place in `rows`.
    threads: HashMap<ThreadId, usize>,
}

impl Gathering {
    /// `listed`, a row a message.
    pub fn by_message(listed: Vec<MessageId>) -> Self {
        Self { rows: listed, ..Self::default() }
    }

    /// The rows, in the list's order.
    pub fn rows(&self) -> &[MessageId] {
        &self.rows
    }

    /// The messages a mark on `chosen` (read or unread, important or not) goes on, each once: while
    /// the list is by conversation, the whole conversation each lies in where its row does
    /// ([`MailStore::conversation_at`]), as its row reads unread or important while any of that
    /// is; else each message alone.
    pub fn marked_together(&self, store: &MailStore, chosen: impl IntoIterator<Item = MessageId>) -> Vec<MessageId> {
        let mut seen = HashSet::new();
        chosen
            .into_iter()
            .flat_map(|id| {
                if self.members.is_empty() {
                    return vec![id];
                }
                let row = self.under.get(&id).or_else(|| store.message(id).and_then(|m| self.threads.get(&m.thread)));
                store.conversation_at(row.map_or(id, |&row| self.rows[row]))
            })
            .filter(|id| seen.insert(*id))
            .collect()
    }

    /// Whether the list shows `message`: as a row, or under one, as a conversation's.
    pub fn shows(&self, message: MessageId) -> bool {
        self.under.contains_key(&message) || self.rows.contains(&message)
    }

    /// The messages `chosen`, of `store`, stand for, each once, in turn: a message of a
    /// conversation listed (one of its rows, or one opened from it, as one cited) stands for every
    /// message the list shows of it, oldest first; any other, for itself.
    pub fn stood_for(&self, store: &MailStore, chosen: impl IntoIterator<Item = MessageId>) -> Vec<MessageId> {
        let row = |id: MessageId| {
            self.under.get(&id).or_else(|| store.message(id).and_then(|message| self.threads.get(&message.thread)))
        };
        let mut seen = HashSet::new();
        chosen
            .into_iter()
            .flat_map(|id| match row(id) {
                Some(&row) => self.members[row].clone(),
                None => vec![id],
            })
            .filter(|id| seen.insert(*id))
            .collect()
    }
}

impl Deref for Gathering {
    type Target = [MessageId];

    fn deref(&self) -> &[MessageId] {
        &self.rows
    }
}

/// What a conversation's row shows of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gathered {
    /// Whose messages it holds, by the name a list goes by, each once, the first to write first:
    /// "me" for the person, at any address they send from.
    pub senders: Vec<String>,
    /// How many messages it holds.
    pub count: usize,
    /// Whether any of them is unread.
    pub unread: bool,
    /// Whether any of them is flagged.
    pub flagged: bool,
    /// Whether any of them is marked important; `None` where its account marks no importance.
    pub important: Option<bool>,
    /// Whether any of them carries files.
    pub files: bool,
}

/// What a list calls the person among those who wrote.
pub(crate) const ME: &str = "me";

impl MailStore {
    /// `listed`, newest first, as one row a conversation: the newest of each, in place, standing
    /// for every message of it `listed` holds.
    pub fn gather(&self, listed: &[MessageId]) -> Gathering {
        let mut gathering = Gathering::default();
        for &id in listed {
            let next = gathering.rows.len();
            let row = match self.message(id) {
                Some(message) => *gathering.threads.entry(message.thread).or_insert(next),
                None => next,
            };
            if row == next {
                gathering.rows.push(id);
                gathering.members.push(Vec::new());
            }
            gathering.members[row].push(id);
            gathering.under.insert(id, row);
        }
        for members in &mut gathering.members {
            members.reverse();
        }
        gathering
    }

    /// The conversation row `row` shows, oldest first: the messages of it that lie as it does,
    /// kept, or thrown away to the same place. Kept mail's row never reaches what lies in Trash,
    /// and Trash's row never what is kept.
    pub fn conversation_at(&self, row: MessageId) -> Vec<MessageId> {
        let Some(m) = self.message(row) else { return Vec::new() };
        let lies = self.discarded(m);
        let mut ids: Vec<MessageId> = self
            .thread_members(m.thread)
            .iter()
            .copied()
            .filter(|id| self.message(*id).is_some_and(|other| self.discarded(other) == lies))
            .collect();
        ids.sort_by_key(|id| self.message(*id).map(|m| (m.received, m.id)));
        ids
    }

    /// What row `row` shows of the conversation it stands for. `None` once it is gone.
    pub fn gathered(&self, row: MessageId) -> Option<Gathered> {
        self.message(row)?;
        let messages: Vec<_> = self.conversation_at(row).into_iter().filter_map(|id| self.message(id)).collect();
        let mine = |email: &str| self.accounts().iter().any(|account: &Account| account.can_send_from(email));
        let mut senders: Vec<String> = Vec::new();
        let mut emails: HashSet<String> = HashSet::new();
        for message in &messages {
            let from = &message.from;
            if !emails.insert(from.email.to_lowercase()) {
                continue;
            }
            let name = if mine(&from.email) { ME.to_owned() } else { from.display_name().to_owned() };
            if !senders.contains(&name) {
                senders.push(name);
            }
        }
        Some(Gathered {
            senders,
            count: messages.len(),
            unread: messages.iter().any(|m| !m.is_read()),
            flagged: messages.iter().any(|m| m.is_flagged()),
            important: messages.first().and_then(|first| {
                self.importance(first).map(|_| messages.iter().any(|m| self.importance(m) == Some(true)))
            }),
            files: messages.iter().any(|m| m.has_files()),
        })
    }
}

#[cfg(test)]
mod tests;
