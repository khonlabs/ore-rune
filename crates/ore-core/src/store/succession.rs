//! A message giving way to another that is the same one to the person: a stand-in to its server's
//! copy ([`standing_in`](super::standing_in)), or a message to what its server says under its name
//! now. What the person did to it that its server hasn't heard, and what is kept of it here alone,
//! its snooze, its muting and whom it went to unseen, go on with the one that takes its place, and what answers it names
//! that one ([`renaming`](super::renaming)). The store remembers which that is for as long as Ore is
//! open, so that whatever knew the message by its id, as what takes a change back does and what the
//! person has open, finds it still ([`MailStore::goes_on_as`]).

use std::sync::Arc;

use jiff::Timestamp;

use crate::{Address, Change, Flags, MailStore, MailboxRole, MessageId, Placement, Request};

/// What of a message goes on with the one that takes its place.
#[derive(Debug)]
pub(super) struct Inheritance {
    from: MessageId,
    /// The change its server is being asked to make.
    request: Option<Request>,
    /// What the person changed beyond that, and when they last did.
    waiting: Option<(Change, Timestamp)>,
    snooze: Option<Timestamp>,
    muted: bool,
    /// The Message-ID answers to it name.
    message_id: Option<Arc<str>>,
    /// Whom it went to unseen.
    bcc: Arc<[Address]>,
}

/// Whether a message its server describes with `bcc` and `flags` may have gone to others unseen: a server
/// that files what it sends itself, as Gmail does through SMTP, keeps it as it was delivered, with no word of
/// them. A draft names everyone it is to go to.
pub(super) fn leaves_out_bcc(bcc: &[Address], flags: Flags) -> bool {
    bcc.is_empty() && !flags.contains(Flags::DRAFT)
}

impl MailStore {
    /// The message that message `id` goes on as: itself, or, once it gave way to another, the one
    /// that has its place now.
    pub fn goes_on_as(&self, id: MessageId) -> MessageId {
        let mut now = id;
        while let Some(next) = self.successors.get(&now) {
            now = *next;
        }
        now
    }

    /// Notes that message `id`, gone from here, goes on as `successor`.
    pub(super) fn passes_to(&mut self, id: MessageId, successor: MessageId) {
        self.successors.insert(id, successor);
    }

    /// Takes message `id` out of the store, for another to take its place: what of it goes on
    /// ([`inherit`](Self::inherit)). None when it isn't here.
    pub(super) fn give_way(&mut self, id: MessageId) -> Option<Inheritance> {
        let message = self.messages.get(&id)?;
        let waiting = match self.servers.copy(id) {
            Some(_) => self.waiting_change(id).zip(self.waiting_since(id)),
            // A stand-in: whatever moved it from where it was filed was the person.
            None => {
                let sent = self.mailbox_with_role(message.account, MailboxRole::Sent)?.id;
                let filed = Placement { mailboxes: vec![sent], flags: Flags::SEEN };
                let organization = self.account(message.account)?.organization;
                let changed = Change::between(&filed, &Placement::of(message), organization);
                changed.map(|change| (change, message.received))
            }
        };
        let inheritance = Inheritance {
            from: id,
            request: self.servers.requests.get(&id).cloned(),
            waiting,
            snooze: self.snoozes.get(&id).copied(),
            muted: self.mutes.contains(&id),
            message_id: message.message_id.clone(),
            bcc: Arc::clone(&message.bcc),
        };
        self.remove(id);
        Some(inheritance)
    }

    /// Has message `id`, a synced one new here, go on as the one that gave way to it with
    /// `inheritance` ([`give_way`](Self::give_way)).
    pub(super) fn inherit(&mut self, id: MessageId, inheritance: Inheritance) {
        let Inheritance { from, request, waiting, snooze, muted, message_id, bcc } = inheritance;
        self.passes_to(from, id);
        if let Some(request) = request {
            self.servers.requests.insert(id, request);
        }
        if let Some((_, since)) = waiting {
            self.servers.waiting.insert(id, since);
        }
        self.show_over(id, waiting.map(|(change, _)| change));
        self.set_muted(id, muted);
        self.set_snooze(id, snooze);
        self.end_snooze_if_filed(id);
        if let Some(was) = message_id {
            self.known_before_as(id, &was);
        }
        if !bcc.is_empty() && self.message(id).is_some_and(|message| leaves_out_bcc(&message.bcc, message.flags)) {
            self.change(id, |message| message.bcc = bcc);
        }
    }
}

#[cfg(test)]
mod tests;
