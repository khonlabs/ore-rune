//! The rest of a conversation, from its account's server. Sync reads each mailbox back only so
//! far, so a conversation the reader opens may lack its older messages, or answers filed where sync
//! has yet to read back to. Each time the message open changes, the server of its account is asked
//! for what it has of the conversation ([`MailStore::thread_search`]) by the account's search worker
//! ([`searching`](super::searching)), and what comes is kept as a search's hits are.
//!
//! A conversation is asked about once while Ore is open, quietly: no one waits for it. One whose
//! asking fails is asked about again when next opened, showing meanwhile what Ore holds. An
//! account waiting for the person to sign in again isn't asked: a try wouldn't change that.

use std::collections::HashMap;
use std::mem;

use ore_core::{AccountId, MailStore, MessageId, ThreadId};

use super::Syncs;
use super::searching::Job;
use crate::App;

/// The conversations asked about since Ore opened.
#[derive(Debug, Default)]
pub(super) struct Threads {
    /// The message open when a conversation was last looked up: one is looked up again once it
    /// changes.
    around: Option<MessageId>,
    /// Each conversation asked about, by its id when asked.
    asked: HashMap<ThreadId, Lookup>,
    /// The messages servers had of the conversations asked about, not yet taken
    /// ([`Threads::take_found`]).
    found: Vec<MessageId>,
}

/// Where asking about a conversation stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lookup {
    /// This account's search worker is asking its server.
    Asking(AccountId),
    /// Its server answered: it isn't asked about again.
    Answered,
}

impl Threads {
    /// `open`, the message open now, once each time it changes: none while it stays the same, or
    /// no message is open.
    fn moved(&mut self, open: Option<MessageId>) -> Option<MessageId> {
        if self.around == open {
            return None;
        }
        self.around = open;
        open
    }

    /// Notes that `found`, what a server has of conversation `thread`, opened at `message`, was
    /// kept in `store`: none when it couldn't say. Neither the conversation nor the one `message`
    /// is in now, which the mail that came may have joined to another, is asked about again; one
    /// whose asking failed is, when next opened.
    pub(super) fn take(
        &mut self,
        store: &MailStore,
        thread: ThreadId,
        message: MessageId,
        found: Option<Vec<MessageId>>,
    ) {
        let Some(found) = found else {
            self.asked.remove(&thread);
            return;
        };
        self.found.extend(found);
        self.asked.insert(thread, Lookup::Answered);
        if let Some(joined) = store.message(message).map(|message| message.thread) {
            self.asked.insert(joined, Lookup::Answered);
        }
    }

    /// The messages that came of asking since they were last taken.
    pub(super) fn take_found(&mut self) -> Vec<MessageId> {
        mem::take(&mut self.found)
    }

    /// `account`'s search worker stopped: what it was asking about is asked again when next
    /// opened.
    pub(super) fn stopped(&mut self, account: AccountId) {
        self.asked.retain(|_, lookup| *lookup != Lookup::Asking(account));
    }

    /// Forgets what the accounts that aren't `kept` were asking about.
    pub(super) fn follow(&mut self, kept: impl Fn(&AccountId) -> bool) {
        self.asked.retain(|_, lookup| match lookup {
            Lookup::Asking(account) => kept(account),
            Lookup::Answered => true,
        });
    }
}

impl Syncs {
    /// Asks the server of `open`'s account for the rest of its conversation, once each time the
    /// message open changes, unless it has been asked or is being asked already. Nothing is asked
    /// of an account Ore doesn't keep in step with its server, or one waiting for the person to
    /// sign in again.
    fn look_up_thread(&mut self, store: &MailStore, open: Option<MessageId>) {
        let Some(message) = self.threads.moved(open) else { return };
        let Some((account, thread, search)) = store.thread_search(message) else { return };
        let reached = self.lines.get(&account).is_some_and(|line| line.syncing.state().waits_for_sign_in().is_none());
        if !reached || self.threads.asked.contains_key(&thread) {
            return;
        }
        if self.hand(store, account, Job::Thread { thread, message, search }).is_ok() {
            self.threads.asked.insert(thread, Lookup::Asking(account));
        }
    }
}

impl App {
    /// Asks the server of the conversation open for the rest of it, once each time the message
    /// open changes; what comes is kept as it comes.
    pub(crate) fn look_up_thread(&mut self) {
        self.syncs.look_up_thread(&self.store, self.selection.open());
    }

    /// Reads what came of asking for the rest of the conversation open: the reader shows it with
    /// what opening it read. Whether there was any unread.
    pub(crate) fn read_rest_of_thread(&mut self) -> bool {
        let found = self.syncs.threads.take_found();
        self.read_rest_of(&found)
    }
}

#[cfg(test)]
mod tests;
