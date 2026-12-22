//! Mail scheduled on its server: written elsewhere, as on Gmail's own page, and kept there to go at
//! the time the person chose. What they schedule in Ore waits in the outbox instead
//! ([`MailStore::schedule`]).
//!
//! Gmail's API and IMAP document no mark of such a message. They do say that its date is when it
//! goes, and that Gmail labels all it has sent as Sent, and drafts as Drafts: so mail from an
//! address the account sends from, dated ahead and in neither, waits to go. In an account of
//! folders, mail the person moved out of Sent looks no different, so none is taken for scheduled.

use jiff::Timestamp;

use crate::{MailStore, MailboxRole, Message, Organization};

/// Where a message is filed that waits no more, or never did: sent, still being written, come to
/// the person, or thrown away.
const SETTLED: [MailboxRole; 5] =
    [MailboxRole::Sent, MailboxRole::Drafts, MailboxRole::Inbox, MailboxRole::Trash, MailboxRole::Junk];

impl MailStore {
    /// When `message` goes, while its server keeps it for the time the person scheduled it for, seen
    /// from `now`.
    pub fn scheduled_for(&self, message: &Message, now: Timestamp) -> Option<Timestamp> {
        let account = self.account(message.account)?;
        let waits = message.received > now
            && account.organization == Organization::Labels
            && account.can_send_from(&message.from.email)
            && !SETTLED.iter().any(|&role| self.lies_in(message, role));
        waits.then_some(message.received)
    }

    /// When the next message scheduled on a server goes, seen from `now`: until then, what waits
    /// stays as it is unless the store changes.
    pub fn next_scheduled(&self, now: Timestamp) -> Option<Timestamp> {
        let ahead = self.accounts.iter().flat_map(|account| self.index.kept_after(&self.messages, account.id, now));
        ahead.filter_map(|message| self.scheduled_for(message, now)).min()
    }
}

#[cfg(test)]
mod tests;
