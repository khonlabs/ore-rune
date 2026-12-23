//! Copies: one message held more than once in an account. Sent to the person and to a list they
//! are on, a message comes once from its sender and once more as the list passes it on, under the
//! same Message-ID, the list's footer under it; sent to themselves, it lies in Sent and again in
//! the Inbox of an account of folders. Gmail keeps the first copy to come and drops the rest; a
//! server that keeps every one, as iCloud does, has them all, and each is a message here as it is
//! there, filed and marked on its own.
//!
//! What reads a conversation shows the message once ([`MailStore::conversation`]), by the copy
//! that shows it ([`Copies::shown`]); a row stands for every copy it lists, and a mark goes on
//! every copy, so reading the message reads them all.
//!
//! Copies are messages of one conversation with one Message-ID, by one author ([`same_author`]). A
//! Message-ID is the sender's word, and public, so a message that merely claims one never hides
//! another author's. A list that writes its own name over the author's, as Google Groups does
//! for a sender whose domain asks it to (DMARC), names the author in Reply-To instead: its copy is
//! still theirs. The copy shown is never the list's while the author's own is at hand, so a copy
//! that only says it came through a list can hide nothing but itself.

use foldhash::HashMap;
use jiff::Timestamp;

use crate::address::same_email;
use crate::{MailStore, Message, MessageId, ThreadId, normalize_message_id};

/// The copies of one message at hand: one or more.
#[derive(Clone, Debug)]
pub(super) struct Copies<'a> {
    /// The copy that shows the message: as its sender wrote it rather than as a list passed it
    /// on, the first of those to come.
    pub shown: &'a Message,
    /// Every copy, in the order they were given.
    pub all: Vec<&'a Message>,
}

impl<'a> Copies<'a> {
    fn of(message: &'a Message) -> Self {
        Self { shown: message, all: vec![message] }
    }

    /// Whether `id` is one of them.
    pub fn holds(&self, id: MessageId) -> bool {
        self.all.iter().any(|copy| copy.id == id)
    }
}

/// Where a copy comes in the order copies show a message by, the first shown first.
fn rank(message: &Message) -> (bool, Timestamp, MessageId) {
    (message.list_id.is_some(), message.received, message.id)
}

/// Whether `a` and `b` are by the same author: from the same address, or one passed on by a list
/// for the other's sender ([`passed_on_for`]).
fn same_author(a: &Message, b: &Message) -> bool {
    same_email(&a.from.email, &b.from.email) || passed_on_for(a, b) || passed_on_for(b, a)
}

/// Whether `copy` came through a list that wrote its own name over the author's and named the
/// author, `other`'s sender, in Reply-To.
fn passed_on_for(copy: &Message, other: &Message) -> bool {
    copy.list_id.is_some() && copy.reply_to.iter().any(|author| same_email(&author.email, &other.from.email))
}

impl MailStore {
    /// `messages` put together by message: each one's copies among them, in the order given, the
    /// messages in the order their first copy comes.
    pub(super) fn by_copies<'a>(&self, messages: impl IntoIterator<Item = &'a Message>) -> Vec<Copies<'a>> {
        let mut found: Vec<Copies> = Vec::new();
        // The messages found by conversation and Message-ID, by their place in `found`: more than
        // one when authors claim the same Message-ID.
        let mut named: HashMap<(ThreadId, String), Vec<usize>> = HashMap::default();
        for message in messages {
            let may_be_one = self.threads.may_hold_copies(message.thread);
            let Some(message_id) = message.message_id.as_deref().filter(|_| may_be_one) else {
                found.push(Copies::of(message));
                continue;
            };
            let places = named.entry((message.thread, normalize_message_id(message_id))).or_default();
            // Against the copy shown alone: a copy that only says it came through a list never
            // joins its author's copies to another's.
            match places.iter().copied().find(|&place| same_author(found[place].shown, message)) {
                Some(place) => {
                    let copies = &mut found[place];
                    copies.all.push(message);
                    if rank(message) < rank(copies.shown) {
                        copies.shown = message;
                    }
                }
                None => {
                    places.push(found.len());
                    found.push(Copies::of(message));
                }
            }
        }
        found
    }
}

#[cfg(test)]
mod tests;
