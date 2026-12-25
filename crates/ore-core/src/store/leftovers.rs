//! What messages that left the outbox may have left among the drafts on their servers, where a
//! server sends the drafts it keeps ([`Leftover`], [`Provider::sends_drafts`](crate::Provider::sends_drafts)): each is to be taken away, or the person would
//! find it in Drafts on every device, looking ready to send. The server is asked as for any request
//! ([`Stage`]), however long it is out of reach, and through Ore closing. It takes one away only
//! while that is still a draft: sent from another device meanwhile, it is mail.

use jiff::Timestamp;

use crate::outbox::Leftover;
use crate::request::{self, Stage};
use crate::{AccountId, Left, MailStore, OutboxId, Queued, RemoteRef, ServerError, StoreError};

/// How many tries taking a draft away is worth to a server that won't.
const CLEARING_TRIES: u32 = 5;

impl MailStore {
    /// `queued` has left the outbox other than by its server answering that it sent it, withdrawn, or found
    /// to have, `gone_as` naming its copy: the draft it left there beside that is to be taken away, at once.
    pub(super) fn leave(&mut self, queued: &Queued, gone_as: Option<&RemoteRef>) {
        let account = self.account(queued.account()).filter(|account| account.provider.sends_drafts());
        let Some(account) = account else { return };
        let (id, account, message_id) = (queued.id, account.id, queued.message_id(account));
        let left = queued.phase.clone().leaves(gone_as);
        if left != Left::Nothing {
            let stage = Stage::first(Timestamp::UNIX_EPOCH);
            self.leftovers.insert(id, Leftover { id, account, message_id, left, stage });
            self.journal.outbox.insert(id);
        }
    }

    /// A try to put message `id` together, under way as it left the outbox, came to `left` at `now`.
    pub(super) fn left_since(&mut self, id: OutboxId, left: Left, now: Timestamp) {
        if let Some(leftover) = self.leftovers.get_mut(&id).filter(|_| left != Left::Nothing) {
            // By its name, that is sure, whatever was tried without it.
            (leftover.left, leftover.stage) = (left, Stage::first(now));
            self.journal.outbox.insert(id);
        }
    }

    /// Starts taking away the oldest of `account`'s leftovers due at `now`, where one is.
    pub(super) fn clear_next(&mut self, account: AccountId, now: Timestamp) -> Option<OutboxId> {
        let mut leftovers = self.leftovers.values_mut().filter(|leftover| leftover.account == account);
        let next = leftovers.find_map(|leftover| {
            let asked = request::step(&mut leftover.stage, request::Event::Tick(now));
            (asked == request::Effect::Ask).then_some(leftover.id)
        });
        self.journal.outbox.extend(next);
        next
    }

    /// What messages gone from the outbox may have left on their servers, oldest first.
    pub fn leftovers(&self) -> impl Iterator<Item = &Leftover> {
        self.leftovers.values()
    }

    /// What message `id` may have left on its server, until that is taken away.
    pub fn leftover(&self, id: OutboxId) -> Option<&Leftover> {
        self.leftovers.get(&id)
    }

    /// Its server has nothing any more of what message `id` left.
    pub fn cleared(&mut self, id: OutboxId) {
        self.answered(id);
        if self.leftovers.remove(&id).is_some() {
            self.journal.outbox.insert(id);
        }
    }

    /// Taking away what message `id` left failed at `now`, for `error`: tried again, later each time,
    /// for as long as no server can be asked, and a few times where it won't. Given up after those,
    /// it is a draft like any other, which the person can delete.
    pub fn not_cleared(&mut self, id: OutboxId, error: &ServerError, now: Timestamp) {
        self.answered(id);
        let Some(leftover) = self.leftovers.get_mut(&id) else { return };
        if error.stops_all() || leftover.stage.tries() < CLEARING_TRIES {
            if request::step(&mut leftover.stage, request::Event::Later(now)) == request::Effect::None {
                return;
            }
        } else {
            self.leftovers.remove(&id);
        }
        self.journal.outbox.insert(id);
    }

    /// Has `account`'s leftovers that wait for a later try taken away at once, at `now`.
    pub(super) fn hurry_leftovers(&mut self, account: AccountId, now: Timestamp) {
        for leftover in self.leftovers.values_mut().filter(|leftover| leftover.account == account) {
            if request::step(&mut leftover.stage, request::Event::Hurry(now)) != request::Effect::None {
                self.journal.outbox.insert(leftover.id);
            }
        }
    }

    /// Takes in `leftover` as it was saved, for [`MailStore::restore`]: one being taken away when Ore
    /// closed is asked for again at once.
    pub(super) fn restore_leftover(&mut self, leftover: Leftover) -> Result<(), StoreError> {
        if self.account(leftover.account).is_none() {
            return Err(StoreError::UnknownAccount(leftover.account));
        }
        if self.is_queued_as(leftover.id) {
            return Err(StoreError::DuplicateQueued(leftover.id));
        }
        self.next_queued = self.next_queued.max(leftover.id.0);
        self.leftovers.insert(leftover.id, Leftover { stage: leftover.stage.reopened(), ..leftover });
        Ok(())
    }
}

#[cfg(test)]
mod tests;
