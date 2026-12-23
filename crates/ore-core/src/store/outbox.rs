//! The outbox: the messages the person sent, each kept with its [`Phase`] until it has gone. Every
//! change of phase is one step of the outbox's state machine ([`outbox::step`]); the store keeps
//! what it leaves, and files the copy Sent keeps once a message has gone
//! ([`standing_in`](super::standing_in)). Where the account's
//! server keeps no copy of what it sends, the message stays on as a [`SentCopy`] until Ore has
//! filed the copy there too. A message whose server lists its copy in Sent before it answered, or
//! though it never did, went: that copy is the one kept, and nothing more is filed.

use jiff::Timestamp;

use crate::outbox::{self, Effect, Event, Failure, Phase, Queued, Receipt, SentCopy};
use crate::request::{self, Stage};
use crate::{
    AccountId, Draft, Flags, Header, MailStore, MailboxId, MailboxRole, MessageId, OutboxId, Placement, ServerError,
    Stamp, StoreError,
};

use super::same_message_id;

/// How many tries a copy for Sent is worth to a server that turns it down.
const FILING_TRIES: u32 = 5;

impl MailStore {
    /// Sends `draft` from its account, stamped `stamp`: it leaves Drafts, and waits in the outbox,
    /// held until `hold_until` for the person to take it back ([`MailStore::take_back`]), then
    /// goes once the clock asks for it ([`MailStore::send_due`]). Refused, the store unchanged,
    /// when its account is gone or it can't go as it is.
    pub fn queue(&mut self, draft: Draft, stamp: Stamp, hold_until: Timestamp) -> Result<OutboxId, StoreError> {
        self.enqueue(draft, stamp, Phase::Held { until: hold_until })
    }

    /// Schedules `draft` to go from its account at `at`, as [`MailStore::queue`] sends it but
    /// waiting for that time, or for the person to send it sooner ([`MailStore::send_now`]) or take
    /// it back. It is dated when it goes; `stamp`'s date is when it was scheduled.
    pub fn schedule(&mut self, draft: Draft, stamp: Stamp, at: Timestamp) -> Result<OutboxId, StoreError> {
        self.enqueue(draft, stamp, Phase::Scheduled { at })
    }

    /// Puts `draft` in the outbox in `phase`, out of Drafts.
    fn enqueue(&mut self, draft: Draft, stamp: Stamp, phase: Phase) -> Result<OutboxId, StoreError> {
        let draft = self.named_anew(draft);
        let account = self.account(draft.account).ok_or(StoreError::UnknownAccount(draft.account))?;
        draft.outgoing(account).map_err(StoreError::Unsendable)?;
        self.discard_draft(&draft.id, None, stamp.date);
        self.next_queued += 1;
        let id = OutboxId(self.next_queued);
        self.outbox.insert(id, Queued { id, draft, stamp, phase });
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

    /// When a message in the outbox next moves on by the clock: a hold ends, a try is due, or a
    /// copy for Sent is to be filed.
    pub fn outbox_due(&self) -> Option<Timestamp> {
        let queued = self.outbox.values().filter_map(|queued| queued.phase.due());
        queued.chain(self.sent_copies.values().filter_map(|copy| copy.stage.due())).min()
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
        due.into_iter().filter(|&id| self.start(id, Event::Tick(now), now)).collect()
    }

    /// Tries `account`'s mail again at once, at `now`, that waits for a later try: messages to go,
    /// and copies for Sent to be filed. Its server was out of reach, and is in reach again.
    pub fn hurry_outbox(&mut self, account: AccountId, now: Timestamp) {
        let waiting: Vec<OutboxId> =
            self.outbox.values().filter(|queued| queued.account() == account).map(|queued| queued.id).collect();
        for id in waiting {
            self.step_outbox(id, Event::Hurry(now));
        }
        for copy in self.sent_copies.values_mut().filter(|copy| copy.account() == account) {
            if request::step(&mut copy.stage, request::Event::Hurry(now)) != request::Effect::None {
                self.journal.outbox.insert(copy.id);
            }
        }
    }

    /// Ore is closing: each message held for the person to take back is past that, and starts on
    /// its way now, oldest first. Gives them, for each to be handed to its account's server.
    pub fn send_held(&mut self) -> Vec<OutboxId> {
        let queued: Vec<OutboxId> = self.outbox.keys().copied().collect();
        queued.into_iter().filter(|&id| self.step_outbox(id, Event::Closing).0 == Effect::Send).collect()
    }

    /// The server took message `id` at `at`, as `receipt` says: it leaves the outbox, and the copy
    /// Sent keeps is filed in its account's Sent, joining its conversation, unless a sync brought
    /// the server's own before its answer came. Where the server keeps no copy of what it sends,
    /// the copy is to be filed there too, from `at` on ([`file_due`](Self::file_due)). A message it
    /// answers is marked answered. Gives the copy here; `None` when the account has no Sent, or the
    /// message wasn't on its way: taken for gone already, its copy listed first
    /// ([`found_in_sent`](Self::found_in_sent)).
    pub fn delivered(&mut self, id: OutboxId, receipt: &Receipt, at: Timestamp) -> Option<MessageId> {
        self.went(id, Event::Sent, receipt, at)
    }

    /// The person says message `id`, whose server never answered, arrived after all: it leaves the
    /// outbox as [`delivered`](Self::delivered) has it, sent when its stamp says, under the Message-ID
    /// it was handed over with. `None` as there, or when it can't have arrived.
    pub fn arrived(&mut self, id: OutboxId) -> Option<MessageId> {
        let queued = self.outbox.get(&id)?;
        let sent = queued.stamp.date;
        let message_id = queued.message_id(self.account(queued.account())?);
        self.went(id, Event::Arrived, &Receipt { message_id, kept_as: None }, sent)
    }

    /// Takes message `id` out of the outbox by `event`, gone at `at` as `receipt` says.
    fn went(&mut self, id: OutboxId, event: Event, receipt: &Receipt, at: Timestamp) -> Option<MessageId> {
        let (Effect::Delivered, Some(queued)) = self.step_outbox(id, event) else { return None };
        self.mark_answered(&queued.draft, at);
        if let Some(kept) = self.kept_copy(queued.account(), receipt) {
            return Some(kept);
        }
        let filed = self.file_stand_in(&queued, receipt, at);
        if filed.is_some() && self.files_sent(queued.account()) {
            let Queued { id, draft, stamp, .. } = queued;
            self.sent_copies.insert(id, SentCopy { id, draft, stamp, filed_as: filed, stage: Stage::first(at) });
        }
        filed
    }

    /// `account`'s server lists `header`, filed in `mailboxes`: in Sent, under a Message-ID a message
    /// in the outbox was handed over with, it is that message's copy, and the message went. It leaves
    /// the outbox as one its server answered for, and what it answers is marked answered; a try of
    /// it still on its way finds it gone, whatever comes of that.
    pub(super) fn found_in_sent(&mut self, account: AccountId, header: &Header, mailboxes: &[MailboxId]) {
        if !self.mailbox_with_role(account, MailboxRole::Sent).is_some_and(|sent| mailboxes.contains(&sent.id)) {
            return;
        }
        let Some(from) = self.account(account) else { return };
        let mut queued = self.outbox.values().filter(|queued| queued.account() == account);
        let went = queued.find(|queued| {
            let ours = queued.message_id(from);
            header.message_ids().any(|id| same_message_id(id, &ours))
        });
        let Some(id) = went.map(|queued| queued.id) else { return };
        if let (Effect::Delivered, Some(queued)) = self.step_outbox(id, Event::Found) {
            self.mark_answered(&queued.draft, header.received);
        }
    }

    /// Starts filing each copy for Sent due at `now`, oldest first, and gives them, for each to be
    /// handed to its account's server.
    pub fn file_due(&mut self, now: Timestamp) -> Vec<OutboxId> {
        let mut due = Vec::new();
        for copy in self.sent_copies.values_mut() {
            if request::step(&mut copy.stage, request::Event::Tick(now)) == request::Effect::Ask {
                due.push(copy.id);
            }
        }
        self.journal.outbox.extend(due.iter().copied());
        due
    }

    /// The copies for Sent yet to be filed on their servers, oldest first.
    pub fn sent_copies(&self) -> impl Iterator<Item = &SentCopy> {
        self.sent_copies.values()
    }

    /// The copy for Sent of message `id`, while it is yet to be filed on its server.
    pub fn sent_copy(&self, id: OutboxId) -> Option<&SentCopy> {
        self.sent_copies.get(&id)
    }

    /// The server of message `id`'s account keeps its copy in Sent now: nothing more is to be done
    /// for it.
    pub fn copy_filed(&mut self, id: OutboxId) {
        if self.sent_copies.remove(&id).is_some() {
            self.journal.outbox.insert(id);
        }
    }

    /// Filing message `id`'s copy in Sent failed at `now`, for `error`: tried again, later each
    /// time, for as long as no server can be asked, and a few times where it turns the copy down,
    /// since what stops it may pass, whatever it says. Given up after those, the copy filed here
    /// stays here alone. Gives the copy when it was given up.
    pub fn copy_not_filed(&mut self, id: OutboxId, error: &ServerError, now: Timestamp) -> Option<SentCopy> {
        let copy = self.sent_copies.get_mut(&id)?;
        if error.stops_all() || copy.stage.tries() < FILING_TRIES {
            if request::step(&mut copy.stage, request::Event::Later(now)) != request::Effect::None {
                self.journal.outbox.insert(id);
            }
            return None;
        }
        let copy = self.sent_copies.remove(&id)?;
        self.journal.outbox.insert(id);
        Some(copy)
    }

    /// The copy Ore was yet to file in Sent on its server of `message`, the one it filed here, is filed
    /// no more: the person deleted it for good, and it would come back from there, or the server has
    /// one already, and would have two.
    pub(super) fn leave_unfiled(&mut self, message: MessageId) {
        let unfiled = self.sent_copies.extract_if(.., |_, copy| copy.filed_as == Some(message));
        self.journal.outbox.extend(unfiled.map(|(id, _)| id));
    }

    /// A try of message `id` failed at `now`, for `failure`. False when it wasn't on its way.
    pub fn not_delivered(&mut self, id: OutboxId, failure: Failure, now: Timestamp) -> bool {
        self.step_outbox(id, Event::Failed(failure, now)).0 == Effect::Changed
    }

    /// Takes message `id` back while it is held or scheduled: Undo. Gives its draft, for the
    /// person to go on with; `None` once it has started on its way.
    pub fn take_back(&mut self, id: OutboxId) -> Option<Draft> {
        self.step_outbox(id, Event::TakeBack).1.map(|queued| queued.draft)
    }

    /// Starts message `id` on its way at `now`: Send Again or Try Now, its tries having failed, or
    /// Send Now, scheduled for later. False when it isn't waiting for that.
    pub fn send_now(&mut self, id: OutboxId, now: Timestamp) -> bool {
        self.start(id, Event::SendNow, now)
    }

    /// Takes message `id` out of the outbox, scheduled or its tries having failed, to change or to
    /// throw away. Gives its draft; `None` when it is held or on its way.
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

    /// Takes in `copy` as it was saved, for [`MailStore::restore`]: a try that was on its way when
    /// Ore closed is made again at once, and looks for what it may have filed first.
    pub(super) fn restore_sent_copy(&mut self, copy: SentCopy) -> Result<(), StoreError> {
        if self.account(copy.account()).is_none() {
            return Err(StoreError::UnknownAccount(copy.account()));
        }
        if self.outbox.contains_key(&copy.id) || self.sent_copies.contains_key(&copy.id) {
            return Err(StoreError::DuplicateQueued(copy.id));
        }
        self.next_queued = self.next_queued.max(copy.id.0);
        self.sent_copies.insert(copy.id, SentCopy { stage: copy.stage.reopened(), ..copy });
        Ok(())
    }

    /// Marks the message `draft` answers, wherever it is filed here, as answered at `at`: its
    /// server keeps that for each app the person reads their mail in, where it can (IMAP).
    fn mark_answered(&mut self, draft: &Draft, at: Timestamp) {
        let Some(answered) = draft.in_reply_to.as_deref() else { return };
        let marked: Vec<(MessageId, Placement)> = (self.accounts.iter())
            .flat_map(|account| self.identified(account.id, answered))
            .filter(|message| !message.flags.contains(Flags::ANSWERED))
            .map(|message| {
                let Placement { mailboxes, flags } = Placement::of(message);
                (message.id, Placement { mailboxes, flags: flags.union(Flags::ANSWERED) })
            })
            .collect();
        for (id, placement) in marked {
            self.place(id, &placement, at);
        }
    }

    /// Whether Ore files the copy of what `account` sends in its server's Sent: its server keeps
    /// none itself, and has a Sent.
    fn files_sent(&self, account: AccountId) -> bool {
        let keeps_sent = self.account(account).is_none_or(|account| account.provider.keeps_sent());
        let sent = self.mailbox_with_role(account, MailboxRole::Sent);
        !keeps_sent && sent.is_some_and(|sent| sent.remote.is_some())
    }

    /// Moves message `id` on by `event` at `now`. True when that starts it on its way: one that
    /// was scheduled is dated now, as it goes then.
    fn start(&mut self, id: OutboxId, event: Event, now: Timestamp) -> bool {
        let scheduled = self.outbox.get(&id).is_some_and(|queued| matches!(queued.phase, Phase::Scheduled { .. }));
        let started = self.step_outbox(id, event).0 == Effect::Send;
        if let (true, Some(queued)) = (started && scheduled, self.outbox.get_mut(&id)) {
            queued.stamp.date = now;
        }
        started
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
}

#[cfg(test)]
pub(super) mod tests;
