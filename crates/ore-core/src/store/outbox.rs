//! The outbox: the messages the person sent, each kept with its [`Phase`] until it has gone. Every
//! change of phase is one step of the outbox's state machine ([`outbox::step`]); the store keeps
//! what it leaves, and files the copy Sent keeps once a message has gone
//! ([`standing_in`](super::standing_in)). Where the account's
//! server keeps no copy of what it sends, the message stays on as a [`SentCopy`] until Ore has
//! filed the copy there too. A message whose server lists its copy in Sent before it answered, or
//! though it never did, went: that copy is the one kept, and nothing more is filed. One that leaves
//! otherwise may leave a draft on its server, which is taken away ([`leftovers`](super::leftovers)).
//!
//! An account's server is asked for one thing at a time ([`MailStore::ask_due`]), and for nothing more until
//! it answered, whatever became of the message meanwhile: a message in line behind another hasn't started,
//! so it can still be taken back, and Ore closing leaves no doubt of it.
//!
//! Where the account's server sends the drafts it keeps, that draft is known here for what it is, by
//! its name or its Message-ID, for as long as it is one: no sync lists it among the person's.

use jiff::Timestamp;

use crate::outbox::{self, COPY_WAIT, Effect, Event, Failed, Failure, Look, Phase, Queued, Receipt, SentCopy, Went};
use crate::request::{self, Stage};
use crate::retry::LONGEST_WAIT;
use crate::{
    AccountId, Draft, Flags, Header, Left, MailStore, MailboxId, MailboxRole, MessageId, OutboxId, Placement,
    RemoteRef, ServerError, Stamp, StoreError,
};

/// How many tries a copy for Sent is worth to a server that turns it down.
const FILING_TRIES: u32 = 5;

impl MailStore {
    /// Sends `draft` from its account, stamped `stamp`: it leaves Drafts, and waits in the outbox,
    /// held until `hold_until` for the person to take it back ([`MailStore::take_back`]), then
    /// goes once the clock asks for it ([`MailStore::ask_due`]). Refused, the store unchanged,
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
        let kept = self.draft_message(&draft.id).map(|filed| {
            let mut kept = self.kept_of(filed, account);
            // The rest of its conversation stays muted without it, until the person ends that.
            kept.muted &= self.is_alone(filed);
            kept
        });
        self.sent_kept.extend(kept.map(|kept| (draft.id.clone(), kept)));
        self.discard_draft(&draft.id, None, stamp.date);
        self.next_queued += 1;
        let id = OutboxId(self.next_queued);
        self.outbox.insert(id, Queued { id, draft, stamp, given: stamp.date, phase });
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

    /// When a server is next to be asked for something of the outbox's ([`ask_due`](Self::ask_due)): past
    /// already where it waited for an answer that has come since.
    pub fn outbox_due(&self) -> Option<Timestamp> {
        self.free_accounts().filter_map(|account| self.next_due(account)).min()
    }

    /// When the first of what `account`'s server is to be asked is due: a hold ends, a try is due, it is
    /// to say what became of a message, a copy for Sent is to be filed, or a draft left there taken away.
    fn next_due(&self, account: AccountId) -> Option<Timestamp> {
        let queued = self.queued_from(account).filter_map(|queued| queued.phase.due());
        let copies = self.sent_copies.values().filter(|copy| copy.account() == account);
        let leftovers = self.leftovers.values().filter(|leftover| leftover.account == account);
        let left = copies.map(|copy| copy.stage).chain(leftovers.map(|leftover| leftover.stage));
        queued.chain(left.filter_map(|stage| stage.due())).min()
    }

    /// The messages in the outbox that go from `account`, oldest first.
    fn queued_from(&self, account: AccountId) -> impl Iterator<Item = &Queued> {
        self.outbox.values().filter(move |queued| queued.account() == account)
    }

    /// The accounts whose servers have answered for all they were asked of the outbox.
    fn free_accounts(&self) -> impl Iterator<Item = AccountId> {
        self.accounts.iter().map(|account| account.id).filter(|account| !self.awaited.contains_key(account))
    }

    /// The account whose server was asked about message `id`, and has yet to answer.
    pub fn awaited_from(&self, id: OutboxId) -> Option<AccountId> {
        self.awaited.iter().find(|(_, asked)| **asked == id).map(|(account, _)| *account)
    }

    /// The server asked about message `id` answered, or was not asked after all: it can be asked for the
    /// next. Each call that keeps an answer says so itself.
    pub fn answered(&mut self, id: OutboxId) {
        self.awaited.retain(|_, asked| *asked != id);
    }

    /// Whether message `id` goes at `now`, or would but for what its account's server is being asked: its
    /// hold or its wait is over, or it is on its way.
    pub fn is_going(&self, id: OutboxId, now: Timestamp) -> bool {
        self.queued(id).is_some_and(|Queued { phase, .. }| {
            phase.is_under_way()
                || !matches!(phase, Phase::Settling { .. }) && phase.due().is_some_and(|due| due <= now)
        })
    }

    /// Moves what is due at `now` on, and gives what servers are to be asked about, each account's one at a
    /// time: the oldest of its messages due, to go or to be looked for, or once none is, a copy for Sent to
    /// be filed or what a message left there to be taken away. An account whose server has yet to answer
    /// for the last waits for that.
    pub fn ask_due(&mut self, now: Timestamp) -> Vec<OutboxId> {
        self.bound_waits(now);
        let free: Vec<AccountId> = self.free_accounts().collect();
        let due = free.into_iter().filter_map(|account| Some((account, self.ask_next(account, now)?)));
        let asked: Vec<(AccountId, OutboxId)> = due.collect();
        self.awaited.extend(asked.iter().copied());
        asked.into_iter().map(|(_, id)| id).collect()
    }

    /// Has nothing in the outbox wait longer from `now` than it was to: by a clock set back since, it would.
    fn bound_waits(&mut self, now: Timestamp) {
        let waiting = self.outbox.values().filter(|queued| queued.phase.due().is_some_and(|due| due > now));
        for id in waiting.map(|queued| queued.id).collect::<Vec<_>>() {
            self.step_outbox(id, Event::Tick(now));
        }
        let latest = now + LONGEST_WAIT;
        let copies = self.sent_copies.values_mut().map(|copy| &mut copy.stage);
        for stage in copies.chain(self.leftovers.values_mut().map(|leftover| &mut leftover.stage)) {
            *stage = stage.no_later_than(latest);
        }
    }

    /// Starts on what `account`'s server is next to be asked at `now`, where anything is due.
    fn ask_next(&mut self, account: AccountId, now: Timestamp) -> Option<OutboxId> {
        let is_due = |queued: &&Queued| queued.phase.due().is_some_and(|due| due <= now);
        let message = self.queued_from(account).find(is_due).map(|queued| queued.id);
        match message {
            Some(id) => self.start(id, now).then_some(id),
            None => self.file_next(account, now).or_else(|| self.clear_next(account, now)),
        }
    }

    /// Tries `account`'s mail again at once, at `now`, that waits for a later try: messages to go,
    /// copies for Sent to be filed, and drafts to be taken away. Its server was out of reach, and is in
    /// reach again.
    pub fn hurry_outbox(&mut self, account: AccountId, now: Timestamp) {
        self.hurry_messages(account, now);
        // A copy not tried yet waits for its server to file one itself, not to be reached.
        self.hurry_copies(now, |copy| copy.account() == account && copy.stage.tries() > 0);
        self.hurry_leftovers(account, now);
    }

    /// Tries `account`'s messages again at once, at `now`, that wait for a later try.
    fn hurry_messages(&mut self, account: AccountId, now: Timestamp) {
        for id in self.queued_from(account).map(|queued| queued.id).collect::<Vec<_>>() {
            self.step_outbox(id, Event::Hurry(now));
        }
    }

    /// `account`'s server turned a message back at `now` as it didn't let Ore in, for `error`: the others
    /// that would go next wait for that with it. A server asked over and over with what it turned down may
    /// lock the account.
    fn bar_messages(&mut self, account: AccountId, error: &str, now: Timestamp) {
        for id in self.queued_from(account).map(|queued| queued.id).collect::<Vec<_>>() {
            self.step_dated(id, Event::Barred(error.to_owned(), now), now);
        }
    }

    /// Ore is closing at `now`: nothing is held any more. Each message held for the person to take back is
    /// due, and each copy for Sent left for its server to file itself.
    pub fn end_holds(&mut self, now: Timestamp) {
        for id in self.outbox.keys().copied().collect::<Vec<_>>() {
            self.step_outbox(id, Event::Closing(now));
        }
        self.hurry_copies(now, |copy| copy.stage.tries() == 0);
    }

    /// Has the copies for Sent that `are` such, and wait, filed at once, at `now`.
    fn hurry_copies(&mut self, now: Timestamp, are: impl Fn(&SentCopy) -> bool) {
        for copy in self.sent_copies.values_mut().filter(|copy| are(copy)) {
            if request::step(&mut copy.stage, request::Event::Hurry(now)) != request::Effect::None {
                self.journal.outbox.insert(copy.id);
            }
        }
    }

    /// The server of message `id` has it ready to be sent at `now`, by `name`. True when it is on its way:
    /// it is to be handed over once the name is on the disk, which tells what became of it whatever
    /// happens then. A message that left the outbox meanwhile, found to have gone in a try before, isn't
    /// sent again: what its server has of it is taken away.
    pub fn prepared(&mut self, id: OutboxId, name: RemoteRef, now: Timestamp) -> bool {
        if let Some(listed) = self.queued(id).and_then(|queued| self.servers.named(queued.account(), &name)) {
            // A sync listed it as any other draft, before anything told it from one.
            self.remove(listed);
        }
        let is_on_its_way = self.step_outbox(id, Event::Prepared(name.clone())).0 == Effect::HandOver;
        if !is_on_its_way {
            self.answered(id);
            self.left_since(id, Left::Spoiled(name), now);
        }
        is_on_its_way
    }

    /// The server took message `id` at `at`, as `receipt` says: it leaves the outbox, and the copy
    /// Sent keeps is filed in its account's Sent, joining its conversation, unless a sync brought
    /// the server's own before its answer came. Where the server keeps no copy of what it sends,
    /// the copy is to be filed there too, [`COPY_WAIT`] later. A message it answers is marked answered, and
    /// what waits for that server to take mail again is due at once. Gives the copy here; `None` when the account has no Sent, or the
    /// message wasn't on its way: taken for gone already, its copy listed first
    /// ([`found_in_sent`](Self::found_in_sent)).
    pub fn delivered(&mut self, id: OutboxId, receipt: &Receipt, at: Timestamp) -> Option<MessageId> {
        self.answered(id);
        let account = self.outbox.get(&id)?.account();
        let filed = self.went(id, Event::Sent, receipt, at);
        self.hurry_messages(account, at);
        filed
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
            self.sent_copies
                .insert(id, SentCopy { id, draft, stamp, filed_as: filed, stage: Stage::first(at + COPY_WAIT) });
        }
        filed
    }

    /// `account`'s server lists `header`, filed in `mailboxes`: no draft, but by the name of the one a
    /// message in the outbox is sent as, or in Sent, under a Message-ID one was handed over with, it is
    /// that message's copy, and the message went. It leaves the outbox as one its server answered for,
    /// and what it answers is marked answered; a try of it still on its way finds it gone, whatever
    /// comes of that.
    pub(super) fn found_in_sent(&mut self, account: AccountId, header: &Header, mailboxes: &[MailboxId]) {
        if self.is_unsent(account, header, mailboxes) {
            return;
        }
        let Some(from) = self.account(account) else { return };
        let sent = self.mailbox_with_role(account, MailboxRole::Sent);
        let is_in_sent = sent.is_some_and(|sent| mailboxes.contains(&sent.id));
        let mut queued = self.outbox.values().filter(|queued| queued.account() == account);
        let went = queued.find(|queued| {
            let is_by_name = queued.phase.name() == Some(&header.reference);
            is_by_name || is_in_sent && header.is_called(&queued.message_id(from))
        });
        let Some(id) = went.map(|queued| queued.id) else { return };
        if let (Effect::Delivered, Some(queued)) = self.step_outbox(id, Event::Found(header.reference.clone())) {
            self.mark_answered(&queued.draft, header.received);
        }
    }

    /// Whether `header`, which `account`'s server lists as a draft filed in `mailboxes`, is one a
    /// message is sent as, not one the person wrote: a message in the outbox, one that left it and
    /// whose draft is yet to be taken away, or one that went, which its server has yet to file in Sent.
    pub(super) fn is_outgoing(&self, account: AccountId, header: &Header, mailboxes: &[MailboxId]) -> bool {
        let Some(from) = self.account(account).filter(|account| account.provider.sends_drafts()) else { return false };
        if !self.is_unsent(account, header, mailboxes) {
            return false;
        }
        let name = &header.reference;
        let is_queued =
            |queued: &Queued| queued.phase.name() == Some(name) || header.is_called(&queued.message_id(from));
        let leftovers = self.leftovers.values().filter(|leftover| leftover.account == account);
        self.outbox.values().filter(|queued| queued.account() == account).any(is_queued)
            || leftovers
                .into_iter()
                .any(|leftover| leftover.left.name() == Some(name) || header.is_called(&leftover.message_id))
            || self.servers.named(account, name).is_some_and(|id| self.stands_in(id))
    }

    /// Starts filing the oldest of `account`'s copies for Sent due at `now`, where one is.
    fn file_next(&mut self, account: AccountId, now: Timestamp) -> Option<OutboxId> {
        let mut copies = self.sent_copies.values_mut().filter(|copy| copy.account() == account);
        let next = copies.find_map(|copy| {
            let asked = request::step(&mut copy.stage, request::Event::Tick(now));
            (asked == request::Effect::Ask).then_some(copy.id)
        });
        self.journal.outbox.extend(next);
        next
    }

    /// The messages that went since this was last asked, in the order they did: however Ore came to know,
    /// from the server's answer, its copy in Sent, or the person.
    pub fn take_went(&mut self) -> Vec<Went> {
        std::mem::take(&mut self.went)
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
        self.answered(id);
        if self.sent_copies.remove(&id).is_some() {
            self.journal.outbox.insert(id);
        }
    }

    /// Filing message `id`'s copy in Sent failed at `now`, for `error`: tried again, later each
    /// time, for as long as no server can be asked, and a few times where it turns the copy down,
    /// since what stops it may pass, whatever it says. Given up after those, the copy filed here
    /// stays here alone. Gives the copy when it was given up.
    pub fn copy_not_filed(&mut self, id: OutboxId, error: &ServerError, now: Timestamp) -> Option<SentCopy> {
        self.answered(id);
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

    /// A try of message `id` failed at `now`, as `failed` says. False when it wasn't on its way.
    pub fn not_delivered(&mut self, id: OutboxId, failed: impl Into<Failed>, now: Timestamp) -> bool {
        let account = self.awaited_from(id);
        self.answered(id);
        let failed = failed.into();
        if let (Some(account), Failure::SignIn(error)) = (account, &failed.why) {
            self.bar_messages(account, error, now);
        }
        let left = failed.left.clone();
        if self.step_outbox(id, Event::Failed(failed, now)).0 == Effect::Changed {
            return true;
        }
        self.left_since(id, left.unwrap_or(Left::Nothing), now);
        false
    }

    /// The server of message `id`, whose answer to a try never came, was asked at `now` what became of
    /// it, and doesn't have it as gone but as `look` says. False when it wasn't being asked.
    pub fn not_settled(&mut self, id: OutboxId, look: Look, now: Timestamp) -> bool {
        self.answered(id);
        self.step_outbox(id, Event::Looked(look, now)).0 == Effect::Changed
    }

    /// Takes message `id` back while it is held or scheduled: Undo. Gives its draft, for the
    /// person to go on with; `None` once it has started on its way. Put back in Drafts
    /// ([`MailStore::save_draft`]), it has the flag, the labels, the snooze and the muting it had there.
    pub fn take_back(&mut self, id: OutboxId) -> Option<Draft> {
        self.step_outbox(id, Event::TakeBack).1.map(|queued| queued.draft)
    }

    /// Has message `id` go at `now`, once what its account's server is being asked is answered: Send Again
    /// or Try Now, its tries having failed, or Send Now, scheduled for later. One that was given up and
    /// certainly didn't go is dated anew, as it goes. False when it isn't waiting for that.
    pub fn send_now(&mut self, id: OutboxId, now: Timestamp) -> bool {
        let was_given_up = |queued: &Queued| matches!(queued.phase, Phase::Unsent { maybe_sent: false, .. });
        let was_given_up = self.outbox.get(&id).is_some_and(was_given_up);
        let is_due = self.step_outbox(id, Event::SendNow(now)).0 == Effect::Changed;
        if let (true, true, Some(queued)) = (is_due, was_given_up, self.outbox.get_mut(&id)) {
            queued.stamp.date = now;
        }
        is_due
    }

    /// Takes message `id` out of the outbox, scheduled or its tries having failed, to change or to
    /// throw away. Gives its draft, which says that it may have gone where it may
    /// ([`Draft::maybe_sent_as`]); `None` when it is held or on its way.
    pub fn withdraw(&mut self, id: OutboxId) -> Option<Draft> {
        let mut queued = self.step_outbox(id, Event::Withdraw).1?;
        if queued.phase.maybe_sent() {
            let sent_as = self.account(queued.account()).map(|account| queued.message_id(account));
            queued.draft.maybe_sent_as.extend(sent_as);
        }
        Some(queued.draft)
    }

    /// Whether message `id` was in the outbox as Ore opened: what is known of it from before is what the
    /// disk was last told, which may not be all that came of it.
    pub fn is_reopened(&self, id: OutboxId) -> bool {
        self.reopened.contains(&id)
    }

    /// Takes in `queued` as it was saved, for [`MailStore::restore`].
    pub(super) fn restore_queued(&mut self, queued: Queued) -> Result<(), StoreError> {
        let Some(account) = self.account(queued.account()) else {
            return Err(StoreError::UnknownAccount(queued.account()));
        };
        let delivery = account.provider.delivery();
        if self.is_queued_as(queued.id) {
            return Err(StoreError::DuplicateQueued(queued.id));
        }
        self.next_queued = self.next_queued.max(queued.id.0);
        self.reopened.insert(queued.id);
        self.outbox.insert(queued.id, Queued { phase: queued.phase.reopened(delivery), ..queued });
        Ok(())
    }

    /// Takes in `copy` as it was saved, for [`MailStore::restore`]: a try that was on its way when
    /// Ore closed is made again at once, and looks for what it may have filed first.
    pub(super) fn restore_sent_copy(&mut self, copy: SentCopy) -> Result<(), StoreError> {
        if self.account(copy.account()).is_none() {
            return Err(StoreError::UnknownAccount(copy.account()));
        }
        if self.is_queued_as(copy.id) {
            return Err(StoreError::DuplicateQueued(copy.id));
        }
        self.next_queued = self.next_queued.max(copy.id.0);
        self.sent_copies.insert(copy.id, SentCopy { stage: copy.stage.reopened(), ..copy });
        Ok(())
    }

    /// Whether a message in the outbox, or what is still to be done for one that left it, has `id`.
    pub(super) fn is_queued_as(&self, id: OutboxId) -> bool {
        self.outbox.contains_key(&id) || self.sent_copies.contains_key(&id) || self.leftovers.contains_key(&id)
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

    /// Starts on message `id`, due at `now`: its server is to be asked for what its phase then says.
    fn start(&mut self, id: OutboxId, now: Timestamp) -> bool {
        self.step_dated(id, Event::Tick(now), now) == Effect::HandOver
    }

    /// Moves message `id` on by `event`, at `now`, and dates it then where that is its scheduled time come:
    /// it goes from there on.
    fn step_dated(&mut self, id: OutboxId, event: Event, now: Timestamp) -> Effect {
        let is_scheduled = |queued: &Queued| matches!(queued.phase, Phase::Scheduled { .. });
        let was_scheduled = self.outbox.get(&id).is_some_and(is_scheduled);
        let effect = self.step_outbox(id, event).0;
        if let Some(queued) = self.outbox.get_mut(&id).filter(|queued| was_scheduled && !is_scheduled(queued)) {
            queued.stamp.date = now;
        }
        effect
    }

    /// Moves message `id` on by `event`, keeping what the step leaves. Gives the step's effect, and
    /// the message when it left the outbox.
    fn step_outbox(&mut self, id: OutboxId, event: Event) -> (Effect, Option<Queued>) {
        let account = self.outbox.get(&id).and_then(|queued| self.account(queued.account()));
        let Some(delivery) = account.map(|account| account.provider.delivery()) else { return (Effect::None, None) };
        let Some(queued) = self.outbox.get_mut(&id) else { return (Effect::None, None) };
        let is_answered_for = event == Event::Sent;
        let gone_as = if let Event::Found(copy) = &event { Some(copy.clone()) } else { None };
        let effect = outbox::step(&mut queued.phase, event, delivery);
        let left = match effect {
            Effect::None => return (effect, None),
            Effect::Changed | Effect::HandOver => None,
            Effect::Delivered | Effect::Removed => {
                self.reopened.remove(&id);
                self.outbox.remove(&id)
            }
        };
        self.journal.outbox.insert(id);
        self.revision += 1;
        if let (Effect::Delivered, Some(queued)) = (effect, &left) {
            self.sent_kept.remove(&queued.draft.id);
            self.went.extend(self.account(queued.account()).map(|account| Went {
                id,
                account: account.id,
                subject: queued.draft.subject.clone(),
                message_id: queued.message_id(account),
            }));
        }
        if let Some(queued) = left.as_ref().filter(|_| !is_answered_for) {
            self.leave(queued, gone_as.as_ref());
        }
        (effect, left)
    }
}

#[cfg(test)]
pub(super) mod tests;
