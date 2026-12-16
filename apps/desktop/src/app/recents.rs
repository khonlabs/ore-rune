//! The conversations the person read last, for the sidebar's Recents: one message of each, the
//! one they opened. A conversation read again keeps its place, so that the list holds still under
//! the pointer that goes down it. Kept from one run to the next.

use ore_core::{MailStore, MessageId};

/// How many there are at most: as many as are looked over at a glance.
const MOST: usize = 8;

/// The conversations read last.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Recents {
    /// The latest come to first.
    read: Vec<MessageId>,
    /// The message open when the person was last looked after: taken out of the list by them, it
    /// stays out until they come to it again.
    open: Option<MessageId>,
}

impl Recents {
    /// The recents as they were kept.
    pub(crate) fn kept(messages: Vec<u64>) -> Self {
        Self { read: messages.into_iter().take(MOST).map(MessageId).collect(), open: None }
    }

    /// What is kept of them.
    pub(crate) fn to_keep(&self) -> Vec<u64> {
        self.read.iter().map(|message| message.0).collect()
    }

    pub(crate) fn messages(&self) -> &[MessageId] {
        &self.read
    }

    /// The person has `open` open: come to just now, its conversation leads the rest, unless it is
    /// among them.
    pub(crate) fn follow(&mut self, store: &MailStore, open: Option<MessageId>) {
        let came_from = std::mem::replace(&mut self.open, open);
        let Some(message) = open.filter(|_| open != came_from) else { return };
        if self.read.iter().any(|&recent| is_one(store, recent, message)) {
            return;
        }
        // Those whose mail is gone make room first.
        self.settle(store);
        self.read.insert(0, message);
        self.read.truncate(MOST);
    }

    /// Lets go of those whose mail is gone.
    pub(crate) fn settle(&mut self, store: &MailStore) {
        self.read.retain(|&recent| store.message(recent).is_some());
    }

    /// Takes the conversation of `message` out.
    pub(crate) fn forget(&mut self, store: &MailStore, message: MessageId) {
        self.read.retain(|&recent| recent != message && !is_one(store, recent, message));
    }
}

/// Whether `message` and `other` are of one conversation, thrown away or not.
fn is_one(store: &MailStore, message: MessageId, other: MessageId) -> bool {
    let thread = |id| store.message(id).map(|message| message.thread);
    thread(message).is_some() && thread(message) == thread(other)
}

#[cfg(test)]
mod tests;
