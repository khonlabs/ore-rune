//! What one message after another says, kept once: years of mail come from a few thousand people, go
//! to the same few lists and are filed in a few dozen mailboxes. What messages name each other by is kept once with the
//! conversations ([`Threads::share_names`](super::threading::Threads::share_names)).

use std::hash::Hash;
use std::sync::Arc;

use foldhash::HashSet;

use crate::{Address, MailboxId, NewMessage};

/// Each thing said, once: a message says it by the same `Arc` as every other that does.
#[derive(Clone, Debug, Default)]
pub(super) struct Alike {
    senders: HashSet<Arc<Address>>,
    /// Whom messages go to, a header's whole list at a time.
    recipients: HashSet<Arc<[Address]>>,
    mailing_lists: HashSet<Arc<str>>,
    /// What messages are filed in together, here and on their servers.
    filings: HashSet<Arc<[MailboxId]>>,
}

impl Alike {
    /// Has `message` say by what is kept here all that one before it said too, and keeps the rest for
    /// those after it.
    pub fn share(&mut self, message: &mut NewMessage) {
        once(&mut self.senders, &mut message.from);
        for list in [&mut message.to, &mut message.cc, &mut message.bcc, &mut message.reply_to] {
            once(&mut self.recipients, list);
        }
        message.list_id.iter_mut().for_each(|list| once(&mut self.mailing_lists, list));
    }

    /// `mailboxes`, sorted and without repeats, as what a message is filed in.
    pub fn filing(&mut self, mailboxes: &[MailboxId]) -> Arc<[MailboxId]> {
        if let Some(same) = self.filings.get(mailboxes) {
            return Arc::clone(same);
        }
        let filing = Arc::from(mailboxes);
        self.filings.insert(Arc::clone(&filing));
        filing
    }

    /// Forgets what no message says any more.
    pub fn forget_unsaid(&mut self) {
        self.senders.retain(|sender| Arc::strong_count(sender) > 1);
        self.recipients.retain(|list| Arc::strong_count(list) > 1);
        self.mailing_lists.retain(|list| Arc::strong_count(list) > 1);
        self.filings.retain(|filing| Arc::strong_count(filing) > 1);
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
