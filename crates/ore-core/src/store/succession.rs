//! A message giving way to another that is the same one to the person: a stand-in to its server's
//! copy ([`standing_in`](super::standing_in)), or a message to what its server says under its name
//! now. What the person did to it that its server hasn't heard, and what is kept of it here alone,
//! its snooze and its muting, go on with the one that takes its place, and what answers it names
//! that one ([`renaming`](super::renaming)).

use jiff::Timestamp;

use crate::{Change, Flags, MailStore, MailboxRole, MessageId, Placement, Request};

/// What of a message goes on with the one that takes its place.
#[derive(Debug)]
pub(super) struct Inheritance {
    /// The change its server is being asked to make.
    request: Option<Request>,
    /// What the person changed beyond that, and when they last did.
    waiting: Option<(Change, Timestamp)>,
    snooze: Option<Timestamp>,
    muted: bool,
    /// The Message-ID answers to it name.
    message_id: Option<String>,
}

impl MailStore {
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
            request: self.servers.requests.get(&id).cloned(),
            waiting,
            snooze: self.snoozes.get(&id).copied(),
            muted: self.mutes.contains(&id),
            message_id: message.message_id.clone(),
        };
        self.remove(id);
        Some(inheritance)
    }

    /// Has message `id`, a synced one new here, go on as the one that gave way to it with
    /// `inheritance` ([`give_way`](Self::give_way)).
    pub(super) fn inherit(&mut self, id: MessageId, inheritance: Inheritance) {
        let Inheritance { request, waiting, snooze, muted, message_id } = inheritance;
        if let Some(request) = request {
            self.servers.requests.insert(id, request);
        }
        if let Some((_, since)) = waiting {
            self.servers.waiting.insert(id, since);
        }
        self.show_over(id, waiting.map(|(change, _)| change));
        self.set_muted(id, muted);
        self.set_snooze(id, snooze);
        self.end_snooze_if_back(id);
        if let Some(was) = message_id {
            self.known_before_as(id, &was);
        }
    }
}

#[cfg(test)]
mod tests;
