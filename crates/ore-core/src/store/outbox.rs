//! The outbox: the messages the person sent, each kept with its [`Phase`] until it has gone. Every
//! change of phase is one step of the outbox's state machine ([`outbox::step`]); the store keeps
//! what it leaves, and files the copy Sent keeps once a message has gone.

use std::sync::Arc;

use jiff::Timestamp;

use super::drafts::{attachment, part};
use crate::outbox::{self, Effect, Event, Failure, Phase, Queued};
use crate::{Body, Draft, Flags, MailStore, MailboxRole, MessageId, NewMessage, OutboxId, Stamp, StoreError};

impl MailStore {
    /// Sends `draft` from its account, stamped `stamp`: it leaves Drafts, and waits in the outbox,
    /// held until `hold_until` for the person to take it back ([`MailStore::take_back`]), then
    /// goes once the clock asks for it ([`MailStore::send_due`]). Refused, the store unchanged,
    /// when its account is gone or it can't go as it is.
    pub fn queue(&mut self, draft: Draft, stamp: Stamp, hold_until: Timestamp) -> Result<OutboxId, StoreError> {
        let account = self.account(draft.account).ok_or(StoreError::UnknownAccount(draft.account))?;
        draft.outgoing(account).map_err(StoreError::Unsendable)?;
        self.discard_draft(&draft.id, None, stamp.date);
        self.next_queued += 1;
        let id = OutboxId(self.next_queued);
        self.outbox.insert(id, Queued { id, draft, stamp, phase: Phase::Held { until: hold_until } });
        self.journal.outbox.insert(id);
        self.revision += 1;
        Ok(id)
    }

    /// The messages in the outbox, oldest first.
    pub fn outbox(&self) -> impl Iterator<Item = &Queued> {
        self.outbox.values()
    }

    pub fn queued(&self, id: OutboxId) -> Option<&Queued> {
        self.outbox.get(&id)
    }

    /// When a message in the outbox next moves on by the clock: a hold ends, or a try is due.
    pub fn outbox_due(&self) -> Option<Timestamp> {
        self.outbox.values().filter_map(|queued| queued.phase.due()).min()
    }

    /// Starts each message due at `now` on its way, oldest first, and gives them, for each to be
    /// handed to its account's server.
    pub fn send_due(&mut self, now: Timestamp) -> Vec<OutboxId> {
        let due: Vec<OutboxId> = self
            .outbox
            .values()
            .filter(|queued| queued.phase.due().is_some_and(|due| due <= now))
            .map(|queued| queued.id)
            .collect();
        due.into_iter().filter(|&id| self.step_outbox(id, Event::Tick(now)).0 == Effect::Send).collect()
    }

    /// The server took message `id` at `at`, sent as `message_id`: it leaves the outbox, and the
    /// copy Sent keeps is filed in its account's Sent, joining its conversation. Gives that copy;
    /// `None` when the account has no Sent, or the message wasn't on its way.
    pub fn delivered(&mut self, id: OutboxId, message_id: &str, at: Timestamp) -> Option<MessageId> {
        match self.step_outbox(id, Event::Sent) {
            (Effect::Delivered, Some(queued)) => self.file_sent(&queued, message_id, at),
            _ => None,
        }
    }

    /// A try of message `id` failed at `now`, for `failure`. False when it wasn't on its way.
    pub fn not_delivered(&mut self, id: OutboxId, failure: Failure, now: Timestamp) -> bool {
        self.step_outbox(id, Event::Failed(failure, now)).0 == Effect::Changed
    }

    /// Takes message `id` back while it is held: Undo. Gives its draft, for the person to go on
    /// with; `None` once it has started on its way.
    pub fn take_back(&mut self, id: OutboxId) -> Option<Draft> {
        self.step_outbox(id, Event::TakeBack).1.map(|queued| queued.draft)
    }

    /// Starts message `id` on its way, its tries having failed: Send Again, Try Now. False when it
    /// isn't waiting for that.
    pub fn send_now(&mut self, id: OutboxId) -> bool {
        self.step_outbox(id, Event::SendNow).0 == Effect::Send
    }

    /// Takes message `id` out of the outbox, its tries having failed, to change or to throw away.
    /// Gives its draft; `None` when it is held or on its way.
    pub fn withdraw(&mut self, id: OutboxId) -> Option<Draft> {
        self.step_outbox(id, Event::Withdraw).1.map(|queued| queued.draft)
    }

    /// Takes in `queued` as it was saved, for [`MailStore::restore`].
    pub(super) fn restore_queued(&mut self, queued: Queued) -> Result<(), StoreError> {
        if self.account(queued.account()).is_none() {
            return Err(StoreError::UnknownAccount(queued.account()));
        }
        if self.outbox.contains_key(&queued.id) {
            return Err(StoreError::DuplicateQueued(queued.id));
        }
        self.next_queued = self.next_queued.max(queued.id.0);
        self.outbox.insert(queued.id, Queued { phase: queued.phase.reopened(), ..queued });
        Ok(())
    }

    /// Moves message `id` on by `event`, keeping what the step leaves. Gives the step's effect, and
    /// the message when it left the outbox.
    fn step_outbox(&mut self, id: OutboxId, event: Event) -> (Effect, Option<Queued>) {
        let Some(queued) = self.outbox.get_mut(&id) else { return (Effect::None, None) };
        let effect = outbox::step(&mut queued.phase, event);
        let left = match effect {
            Effect::None => return (effect, None),
            Effect::Changed | Effect::Send => None,
            Effect::Delivered | Effect::Removed => self.outbox.remove(&id),
        };
        self.journal.outbox.insert(id);
        self.revision += 1;
        (effect, left)
    }

    /// Files the copy of `queued` Sent keeps, sent at `at` as `message_id`: from, to and about what
    /// it went, saying what it said and carrying its files. `None` when its account or the
    /// account's Sent is gone.
    fn file_sent(&mut self, queued: &Queued, message_id: &str, at: Timestamp) -> Option<MessageId> {
        let account = self.account(queued.account())?;
        let sent = self.mailbox_with_role(account.id, MailboxRole::Sent)?;
        let draft = &queued.draft;
        // It went as it read when it was queued, which the store checked.
        let outgoing = draft.outgoing(account).ok()?;
        let new = NewMessage {
            account: account.id,
            mailboxes: vec![sent.id],
            from: outgoing.from,
            to: outgoing.to,
            cc: outgoing.cc,
            bcc: outgoing.bcc,
            reply_to: outgoing.reply_to,
            subject: outgoing.subject,
            preview: draft.preview(),
            received: at,
            flags: Flags::SEEN,
            message_id: Some(message_id.to_owned()),
            in_reply_to: outgoing.in_reply_to,
            references: outgoing.references,
            thread_hint: None,
            attachments: draft.files.iter().enumerate().map(|(index, file)| attachment(index, file)).collect(),
        };
        let id = MessageId(self.next_message + 1);
        // Its account and its Sent are there, found above: nothing else refuses a message.
        self.insert(id, new).ok()?;
        for (index, file) in draft.files.iter().enumerate() {
            self.journal.files.insert((id, part(index)), Arc::clone(&file.data));
        }
        self.journal.bodies.insert(id, Body::text(draft.text.clone()));
        self.text_revision += 1;
        Some(id)
    }
}

#[cfg(test)]
mod tests;
