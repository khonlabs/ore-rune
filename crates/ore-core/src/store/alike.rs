//! What one message after another says alike, kept once. Years of mail come from a few thousand
//! people and go to the same few lists of them, and every answer names the whole conversation
//! before it by `Message-ID`: kept with each message, those would take more room than all the rest
//! of it.

use std::hash::Hash;
use std::sync::Arc;

use foldhash::HashSet;

use crate::{Address, NewMessage};

/// Each thing said, once: a message says it by the same `Arc` as every other that does.
#[derive(Clone, Debug, Default)]
pub(super) struct Alike {
    senders: HashSet<Arc<Address>>,
    /// Whom messages go to, a header's whole list at a time.
    lists: HashSet<Arc<[Address]>>,
    /// `Message-ID`s, the providers' conversation ids and mailing lists.
    names: HashSet<Arc<str>>,
}

impl Alike {
    /// Has `message` say by what is kept here all that one before it said too, and keeps the rest for
    /// those after it.
    pub fn share(&mut self, message: &mut NewMessage) {
        once(&mut self.senders, &mut message.from);
        for list in [&mut message.to, &mut message.cc, &mut message.bcc, &mut message.reply_to] {
            once(&mut self.lists, list);
        }
        let named = [&mut message.message_id, &mut message.in_reply_to, &mut message.thread_hint, &mut message.list_id];
        named.into_iter().flatten().for_each(|name| once(&mut self.names, name));
        if let Some(references) = Arc::get_mut(&mut message.references) {
            references.iter_mut().for_each(|name| once(&mut self.names, name));
        }
    }

    /// Forgets what no message says any more.
    pub fn forget_unsaid(&mut self) {
        self.senders.retain(|sender| Arc::strong_count(sender) > 1);
        self.lists.retain(|list| Arc::strong_count(list) > 1);
        self.names.retain(|name| Arc::strong_count(name) > 1);
    }
}

/// Has `said` be the one of `kept` that says the same, or keeps it as that.
fn once<T: Eq + Hash + ?Sized>(kept: &mut HashSet<Arc<T>>, said: &mut Arc<T>) {
    match kept.get(said) {
        Some(same) => said.clone_from(same),
        None => _ = kept.insert(Arc::clone(said)),
    }
}

#[cfg(test)]
mod tests;
