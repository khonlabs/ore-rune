//! The message list by conversation, as Gmail lists mail: one row a conversation, standing for
//! every message of it that lies where the row does, and acting on them all.

use std::collections::HashSet;

use crate::{Account, MailStore, MessageId, ThreadId};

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
    /// Whether any of them carries files.
    pub files: bool,
}

/// What a list calls the person among those who wrote.
pub(crate) const ME: &str = "me";

impl MailStore {
    /// `listed`, newest first, as one row a conversation: the newest of each, in place.
    pub fn conversation_rows(&self, listed: &[MessageId]) -> Vec<MessageId> {
        let mut seen: HashSet<ThreadId> = HashSet::new();
        listed
            .iter()
            .copied()
            .filter(|id| self.message(*id).is_none_or(|message| seen.insert(message.thread)))
            .collect()
    }

    /// The messages a conversation's row `row` stands for, oldest first: those of its conversation
    /// that lie as it does, kept, or thrown away to the same place. Kept mail's row never reaches
    /// what lies in Trash, and Trash's row never what is kept.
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

    /// Every message the conversation rows `rows` stand for ([`MailStore::conversation_at`]), each
    /// once, newest conversation's first.
    pub fn conversations_at(&self, rows: impl IntoIterator<Item = MessageId>) -> Vec<MessageId> {
        let mut seen = HashSet::new();
        rows.into_iter().flat_map(|row| self.conversation_at(row)).filter(|id| seen.insert(*id)).collect()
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
            files: messages.iter().any(|m| m.has_files()),
        })
    }
}

#[cfg(test)]
mod tests;
