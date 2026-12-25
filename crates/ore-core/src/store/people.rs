//! Whom the person exchanges mail with, as [`People`] met in mail.

use std::cmp::Reverse;
use std::collections::HashSet;

use crate::people::{Met, People};
use crate::{Discarded, MailStore, MailboxId, Message};

impl MailStore {
    /// Whether `email` is the person themself: where an account's mail comes, or an address one sends
    /// from.
    pub fn is_person(&self, email: &str) -> bool {
        self.accounts().iter().any(|account| account.owns(email) || account.can_send_from(email))
    }

    /// Meets everyone on the `newest` messages: who sent each, and whom it went to and was copied
    /// to, those on the person's own mail as whom they wrote to. Mail filed in Junk is no one's to
    /// suggest, and a Bcc line is its sender's secret.
    pub fn meet_correspondents(&self, people: &mut People, newest: usize) {
        let junk: HashSet<MailboxId> =
            self.mailboxes.iter().filter(|m| m.discarded() == Some(Discarded::Junk)).map(|m| m.id).collect();
        let mut messages: Vec<&Message> = self
            .messages
            .values()
            .map(|message| &**message)
            .filter(|message| !message.mailboxes.iter().any(|mailbox| junk.contains(mailbox)))
            .collect();
        if messages.len() > newest {
            messages.select_nth_unstable_by_key(newest, |message| Reverse(message.received));
            messages.truncate(newest);
        }
        for message in messages {
            let theirs = std::iter::once(&*message.from).chain(message.recipients());
            if self.is_person(&message.from.email) {
                for address in theirs.skip(1) {
                    people.meet(&address.name, &address.email, Met::WrittenTo);
                }
            } else {
                for address in theirs {
                    people.meet(&address.name, &address.email, Met::InMail);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
