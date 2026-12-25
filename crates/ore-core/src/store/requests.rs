//! What each account's server is asked, so it has what changed here: each synced message's
//! change, and each message gone from here for good, deleted or the copy of a draft let go of. A synced message shows its server's copy with the
//! change being asked made over it, and over that the change that waits; whatever moves beneath
//! (the server's own changes, a request answered or refused) leaves what waits standing over it.
//! A draft on its way to its server goes whole, flags and all: what changed of it waits for its
//! upload ([`uploads`](super::uploads)). What Ore doesn't know its server's name for is asked nothing
//! until it does ([`sought`](super::sought)).

use std::cmp::Reverse;
use std::collections::{BTreeSet, HashSet};

use jiff::Timestamp;

use crate::request::{Effect, Event, HOLD, step};
use crate::{
    AccountId, Call, Change, Deletion, Discarded, Flags, Header, MailStore, MailboxId, MailboxRole, MessageId, Outcome,
    Placement, Provider, Refile, RemoteMailboxId, RemoteRef, Request, ServerCopy, Stage, StoreError, Upload, Work,
};

use super::journal::NameKey;

impl MailStore {
    /// The change message `id`'s server is being asked to make, when there is one.
    pub fn request(&self, id: MessageId) -> Option<&Request> {
        self.servers.requests.get(&id)
    }

    /// When message `id` was last changed here beyond what its server has been asked: none when
    /// the server has been asked all of it.
    pub fn waiting_since(&self, id: MessageId) -> Option<Timestamp> {
        self.servers.waiting.get(&id).copied()
    }

    /// When `account`'s server next has something to be asked or sent, a message in doubt asked for
    /// again among it ([`claim_doubtful`](Self::claim_doubtful)): none while there is nothing, or
    /// all there is awaits an answer or a request or an upload ahead of it, or its server's name for the
    /// message.
    pub fn requests_due(&self, account: AccountId) -> Option<Timestamp> {
        let requests = self.askable(account).filter_map(|(_, request)| request.stage.due());
        let doomed = self.doomed_of(account).filter_map(|(_, deletion)| deletion.stage()?.due());
        let waiting = self.releasable(account).map(|(_, since)| since + HOLD);
        let uploads = self.uploads_of(account).filter_map(|(_, upload)| upload.stage()?.due());
        let doubtful = self.doubtful_of(account).filter_map(|(_, stage)| stage.due());
        requests.chain(doomed).chain(waiting).chain(uploads).chain(doubtful).min()
    }

    /// Hands out what `account`'s server is to be asked at `now`, as calls: each change whose hold
    /// is over and that no request is ahead of, and each request and deletion due again. Each is
    /// handed out once, until its call is answered ([`answer`](Self::answer)); messages asked the
    /// same thing at the same try go in one call.
    ///
    /// It is a lot at a time, of as many messages as its server changes in a few seconds
    /// ([`Provider::changes_at_once`]); the rest stays due. What there is least of goes first, and what
    /// was done last of what is asked the same, so that nothing the person does waits behind thousands.
    pub fn claim(&mut self, account: AccountId, now: Timestamp) -> Vec<Call> {
        let Some(most) = self.account(account).map(|account| account.provider.changes_at_once()) else {
            return Vec::new();
        };
        self.release_waiting(account, now, |since| since + HOLD <= now);
        let mut alike = self.due(account, now);
        alike.sort_by_key(|alike| alike.asked.len());
        let mut calls = Vec::new();
        let mut left = most;
        for Alike { work, from, tries, mut asked } in alike {
            asked.sort_by_key(|(at, _)| Reverse(*at));
            asked.truncate(left);
            if asked.is_empty() {
                break;
            }
            left -= asked.len();
            let references = asked.into_iter().filter_map(|(_, asked)| self.ask(asked, now)).collect();
            calls.push(Call { account, work, references, from, tries: tries + 1 });
        }
        calls
    }

    /// What `account`'s server is to be asked at `now`, together where it is the same, with since when
    /// each is due. What can't be asked, or needs to be no more, is let go of.
    fn due(&mut self, account: AccountId, now: Timestamp) -> Vec<Alike> {
        let mut due: Vec<Alike> = Vec::new();
        let mut gather = |work: Work, from: Option<RemoteMailboxId>, stage: &Stage, asked: Asked| {
            let Some(at) = stage.due().filter(|at| *at <= now) else { return };
            let tries = stage.tries();
            let is_alike = |alike: &&mut Alike| alike.tries == tries && alike.work == work && alike.from == from;
            match due.iter_mut().find(is_alike) {
                Some(alike) => alike.asked.push((at, asked)),
                None => due.push(Alike { work, from, tries, asked: vec![(at, asked)] }),
            }
        };
        let mut unaskable = Vec::new();
        for (id, request) in self.askable(account) {
            match request.change.named(|mailbox| self.mailbox(*mailbox)?.remote.clone()) {
                Some(change) => {
                    let from = self.leaves_from(account, id, request);
                    gather(Work::Change(change), from, &request.stage, Asked::Change(id));
                }
                // A mailbox with no name on the server can't be asked for.
                None => unaskable.push(id),
            }
        }
        let mut over = Vec::new();
        for (key, deletion) in self.doomed_of(account) {
            match (deletion.work(), deletion.stage()) {
                (Some(work), Some(stage)) => gather(work, None, stage, Asked::Deletion(key.clone())),
                _ if deletion.is_over(now) => over.push(key.1.clone()),
                _ => {}
            }
        }
        unaskable.into_iter().for_each(|id| self.drop_request(id));
        over.into_iter().for_each(|reference| self.undoom(account, &reference));
        due
    }

    /// The mailbox `account`'s message `id` is to be filed out of by `request` ([`Call::from`]).
    fn leaves_from(&self, account: AccountId, id: MessageId, request: &Request) -> Option<RemoteMailboxId> {
        let outlives_moves = |provider: &Provider| !provider.names_by_mailbox();
        self.account(account).filter(|account| outlives_moves(&account.provider))?;
        match (&request.change.refile, &*self.servers.copy(id)?.mailboxes) {
            (Some(Refile::To(_)), [mailbox]) => self.mailbox(*mailbox)?.remote.clone(),
            _ => None,
        }
    }

    /// Notes that the server is asked `asked` at `now`: the message to ask it of.
    fn ask(&mut self, asked: Asked, now: Timestamp) -> Option<RemoteRef> {
        match asked {
            Asked::Change(id) => {
                let reference = self.servers.copy(id)?.reference.clone()?;
                step(&mut self.servers.requests.get_mut(&id)?.stage, Event::Tick(now));
                self.journal.messages.insert(id);
                Some(reference)
            }
            Asked::Deletion(key) => {
                step(self.servers.doomed.get_mut(&key)?.stage_mut()?, Event::Tick(now));
                self.journal.doomed.insert(key.clone());
                Some(key.1)
            }
        }
    }

    /// Takes what became, at `now`, of the messages of `call`, which [`claim`](Self::claim) handed out,
    /// or a part of them. A message no longer asked what the call asked, as one deleted or replaced
    /// since, is let be.
    pub fn answer(&mut self, call: &Call, outcome: Outcome, now: Timestamp) {
        match &outcome {
            Outcome::Done { renamed } => {
                renamed.iter().for_each(|(old, new)| self.rename_doom(call.account, old, new));
            }
            // One deleted for good here meanwhile needs deleting no more.
            Outcome::Gone => call.references.iter().for_each(|gone| self.undoom(call.account, gone)),
            Outcome::Later | Outcome::Elsewhere | Outcome::Refused => {}
        }
        for reference in &call.references {
            match &call.work {
                Work::Change(_) => {
                    self.settle_sought(call.account, reference, &outcome, call.tries);
                    self.answer_change(call, reference, &outcome, now);
                }
                Work::DeleteForever | Work::LetGo(_) => self.answer_doom(call, reference, &outcome, now),
            }
        }
    }

    /// Asks `account`'s server at once, at `now`, what waits for a later try: the way to it is
    /// open again.
    pub fn hurry(&mut self, account: AccountId, now: Timestamp) {
        let requested: Vec<MessageId> = self.requests_of(account).map(|(id, _)| id).collect();
        for id in requested {
            let Some(request) = self.servers.requests.get_mut(&id) else { continue };
            if step(&mut request.stage, Event::Hurry(now)) != Effect::None {
                self.journal.messages.insert(id);
            }
        }
        let doomed: Vec<NameKey> = self.doomed_of(account).map(|(key, _)| key.clone()).collect();
        for key in doomed {
            let Some(stage) = self.servers.doomed.get_mut(&key).and_then(Deletion::stage_mut) else { continue };
            if step(stage, Event::Hurry(now)) != Effect::None {
                self.journal.doomed.insert(key);
            }
        }
        let uploads: Vec<MessageId> = self.uploads_of(account).map(|(id, _)| id).collect();
        for id in uploads {
            let Some(Upload::Going { stage, .. }) = self.servers.uploads.get_mut(&id) else { continue };
            if step(stage, Event::Hurry(now)) != Effect::None {
                self.journal.messages.insert(id);
            }
        }
        self.hurry_doubtful(account, now);
    }

    /// How many of `account`'s messages changed or deleted here its server doesn't have so yet.
    pub fn unsent_changes(&self, account: AccountId) -> usize {
        let requested = self.requests_of(account).map(|(id, _)| id);
        let changed: BTreeSet<MessageId> = requested.chain(self.waiting_of(account).map(|(id, _)| id)).collect();
        let sought = self.servers.sought.iter().filter(|(_, sought)| sought.account == account);
        let sought = sought.map(|((id, _), _)| id).collect::<BTreeSet<_>>().len();
        changed.len() + self.doomed_of(account).filter(|(_, deletion)| deletion.stage().is_some()).count() + sought
    }

    /// Whether `account`'s server lacks anything done here that it could yet take: a message changed
    /// or deleted, or a draft's latest save. A draft it refused waits for the person.
    pub fn has_unsent(&self, account: AccountId) -> bool {
        self.unsent_changes(account) > 0 || self.uploads_of(account).any(|(_, upload)| upload.stage().is_some())
    }

    /// Notes that message `id` was shown otherwise at `now`: when it is synced, it now waits for
    /// its server to be asked, unless it shows what the server has been asked already.
    pub(super) fn changed_here(&mut self, id: MessageId, now: Timestamp) {
        let (Some(base), Some(message)) = (self.base(id), self.messages.get(&id)) else { return };
        if base == Placement::of(message) {
            self.servers.waiting.remove(&id);
        } else {
            self.servers.waiting.insert(id, now);
        }
        self.journal.messages.insert(id);
    }

    /// Notes that message `id`, deleted for good at `now`, is to be deleted from its server too,
    /// when it is synced.
    pub(super) fn doom(&mut self, id: MessageId, now: Timestamp) {
        self.delete_copy(id, Deletion::first(now));
    }

    /// Notes that the message its server calls `reference` in `account` is to go from there, as
    /// `deletion` says.
    pub(super) fn doom_named(&mut self, account: AccountId, reference: RemoteRef, deletion: Deletion) {
        let key = (account, reference);
        self.servers.doomed.insert(key.clone(), deletion);
        self.journal.doomed.insert(key);
    }

    /// Whether `account`'s message `header` describes, which its server files in `mailboxes`, went
    /// from here for good and is to stay gone: its server is yet to delete it, or has it in its Trash
    /// still. One put back elsewhere since is wanted again, and forgotten as deleted, and so is the copy
    /// of a draft let go of that was sent or written on elsewhere since.
    pub(super) fn stays_deleted(&mut self, account: AccountId, header: &Header, mailboxes: &[MailboxId]) -> bool {
        let stays = self.is_doomed(account, &header.reference, mailboxes)
            && !self.is_no_copy_any_more(account, header, mailboxes);
        if !stays {
            self.undoom(account, &header.reference);
        }
        stays
    }

    /// Whether what `header` describes, filed in `mailboxes`, was the copy of a draft Ore lets go of and
    /// is none any more: what another device made of it since. Only a server that changes drafts in
    /// place still calls it what it did. One that may be either is Ore's copy until its server is asked
    /// to delete it, and looks ([`Work::LetGo`]).
    fn is_no_copy_any_more(&self, account: AccountId, header: &Header, mailboxes: &[MailboxId]) -> bool {
        let key = (account, header.reference.clone());
        let Some(Deletion::LettingGo { version, .. }) = self.servers.doomed.get(&key) else { return false };
        let says_as_let_go = || header.version.as_ref()?.says_as(version.as_ref()?);
        self.changes_drafts_in_place(account)
            && (!self.is_draft_there(account, header, mailboxes) || says_as_let_go() == Some(false))
    }

    /// Whether what `header` describes, filed in `mailboxes`, is a draft on `account`'s server.
    pub(super) fn is_draft_there(&self, account: AccountId, header: &Header, mailboxes: &[MailboxId]) -> bool {
        let drafts = self.mailbox_with_role(account, MailboxRole::Drafts);
        header.flags.contains(Flags::DRAFT) || drafts.is_some_and(|drafts| mailboxes.contains(&drafts.id))
    }

    /// Whether `account`'s server changes a draft written on elsewhere in place, under its name.
    pub(super) fn changes_drafts_in_place(&self, account: AccountId) -> bool {
        self.account(account).is_some_and(|account| account.provider.changes_drafts_in_place())
    }

    /// Whether `account`'s message its server calls `reference` went from here for good and, filed in
    /// `mailboxes` as its server says, is yet to go from there: nothing is decided by asking.
    pub(super) fn is_doomed(&self, account: AccountId, reference: &RemoteRef, mailboxes: &[MailboxId]) -> bool {
        match self.servers.doomed.get(&(account, reference.clone())) {
            None => false,
            Some(Deletion::Asked(_) | Deletion::LettingGo { .. }) => true,
            Some(Deletion::Trashed { .. }) => {
                mailboxes.iter().any(|mailbox| self.discarded_in(*mailbox) == Some(Discarded::Trash))
            }
        }
    }

    /// Forgets that `account`'s message its server calls `reference` was deleted for good: the
    /// server has none of that name any more, or it is wanted again.
    pub(super) fn undoom(&mut self, account: AccountId, reference: &RemoteRef) {
        let key = (account, reference.clone());
        if self.servers.doomed.remove(&key).is_some() {
            self.journal.doomed.insert(key);
        }
    }

    /// Where message `id` stands on its server once the change being asked is made: what what
    /// waits is made over. None when the message isn't synced.
    pub(super) fn base(&self, id: MessageId) -> Option<Placement> {
        let copy = self.servers.copy(id)?;
        Some(self.base_on(id, copy))
    }

    /// Where message `id` stands on a server holding `copy`, once the change being asked is made.
    pub(super) fn base_on(&self, id: MessageId, copy: &ServerCopy) -> Placement {
        let server = copy.placement();
        match self.servers.requests.get(&id) {
            Some(request) => request.change.applied_to(&server),
            None => server,
        }
    }

    /// The change that waits for message `id`'s server to be asked: what turns where it will
    /// stand into what it shows. None when nothing waits.
    pub(super) fn waiting_change(&self, id: MessageId) -> Option<Change> {
        let message = self.messages.get(&id)?;
        let organization = self.account(message.account)?.organization;
        Change::between(&self.base(id)?, &Placement::of(message), organization)
    }

    /// Shows message `id` as its server will stand with `waiting` made over it, once what lies
    /// beneath changed. Nothing waits any more when it shows what the server has been asked.
    pub(super) fn show_over(&mut self, id: MessageId, waiting: Option<Change>) {
        let (Some(base), Some(message)) = (self.base(id), self.messages.get(&id)) else { return };
        let shown = waiting.map_or_else(|| base.clone(), |change| change.applied_to(&base));
        if shown == base && self.servers.waiting.remove(&id).is_some() {
            self.journal.messages.insert(id);
        }
        if Placement::of(message) != shown {
            self.show_as(id, shown);
        }
    }

    /// Takes back message `id`'s request as it was saved.
    pub(super) fn restore_request(&mut self, id: MessageId, request: Request) -> Result<(), StoreError> {
        let account = self.synced(id)?;
        let mailboxes: Vec<_> = request.change.mailboxes().copied().collect();
        self.check_filing(account, &mailboxes)?;
        let request = Request { stage: request.stage.reopened(), ..request };
        self.servers.requests.insert(id, request);
        Ok(())
    }

    /// Takes back when message `id` was last changed beyond what its server had been asked, as
    /// it was saved.
    pub(super) fn restore_waiting(&mut self, id: MessageId, since: Timestamp) -> Result<(), StoreError> {
        self.synced(id)?;
        self.servers.waiting.insert(id, since);
        Ok(())
    }

    /// Takes back a message of `account`'s deleted for good, as it was saved. One that is here all
    /// the same is wanted, and its deletion forgotten: its server isn't asked to delete it.
    pub(super) fn restore_doom(
        &mut self,
        account: AccountId,
        reference: RemoteRef,
        deletion: Deletion,
    ) -> Result<(), StoreError> {
        if self.account(account).is_none() {
            return Err(StoreError::UnknownAccount(account));
        }
        if self.servers.named(account, &reference).is_none() {
            self.servers.doomed.insert((account, reference), deletion.reopened());
        }
        Ok(())
    }

    /// The account of message `id`, which a saved request or change is for: a synced message.
    fn synced(&self, id: MessageId) -> Result<AccountId, StoreError> {
        match self.messages.get(&id) {
            Some(message) if self.servers.copy(id).is_some() => Ok(message.account),
            _ => Err(StoreError::UnknownMessage(id)),
        }
    }

    /// Ends the hold on every change and draft made here, at `now`: the person has turned from Ore,
    /// so each goes to its server at once, where they may look next. One behind a request or an
    /// upload goes once that is answered. A change can still be taken back: its server is asked to.
    pub fn end_hold(&mut self, now: Timestamp) {
        let accounts: Vec<AccountId> = self.accounts().iter().map(|account| account.id).collect();
        for account in accounts {
            self.release_waiting(account, now, |_| true);
        }
        self.release_uploads(now);
    }

    /// Asks for each change of `account`'s made at a time that is `over`, its hold done, and that
    /// no request or upload is ahead of: it becomes the message's request, due at `now`.
    fn release_waiting(&mut self, account: AccountId, now: Timestamp, over: impl Fn(Timestamp) -> bool) {
        let released: Vec<MessageId> =
            self.releasable(account).filter(|(_, since)| over(*since)).map(|(id, _)| id).collect();
        for id in released {
            let change = self.waiting_change(id);
            self.servers.waiting.remove(&id);
            if let Some(change) = change {
                self.servers.requests.insert(id, Request { change, stage: Stage::first(now) });
            }
            self.journal.messages.insert(id);
        }
    }

    /// The server's answer, at `now`, to asking `call` of the message it calls `reference`.
    fn answer_change(&mut self, call: &Call, reference: &RemoteRef, outcome: &Outcome, now: Timestamp) {
        let Some(id) = self.servers.named(call.account, reference) else { return };
        if !self.is_asked(id, call) {
            return;
        }
        match outcome {
            Outcome::Done { renamed } => {
                let renamed = renamed.iter().find(|(old, _)| old == reference).map(|(_, new)| new.clone());
                self.made(call.account, id, renamed);
            }
            Outcome::Gone => self.copy_gone(call.account, id),
            Outcome::Later | Outcome::Elsewhere => {
                if let Some(request) = self.servers.requests.get_mut(&id) {
                    step(&mut request.stage, Event::Later(now));
                    self.journal.messages.insert(id);
                }
            }
            Outcome::Refused => self.drop_request(id),
        }
    }

    /// Whether message `id` is being asked what `call` asks, at the call's try.
    fn is_asked(&self, id: MessageId, call: &Call) -> bool {
        let Some(request) = self.servers.requests.get(&id) else { return false };
        let asked = matches!(request.stage, Stage::Asked { tries, .. } if tries == call.tries);
        let same = request.change.named(|mailbox| self.mailbox(*mailbox)?.remote.clone());
        asked && same.is_some_and(|change| call.work == Work::Change(change))
    }

    /// Message `id`'s server made the change it was asked, giving the message `renamed` as its new
    /// name if it said one: one moved on a server that calls a message by its mailbox has another there
    /// all the same, which it is then sought for. When the server's word on it under that name came
    /// meanwhile, that stands for it, and the message it came as goes.
    pub(super) fn made(&mut self, account: AccountId, id: MessageId, renamed: Option<RemoteRef>) {
        let Some(copy) = self.servers.copy(id).cloned() else { return };
        let waiting = self.waiting_change(id);
        let placed = self.base_on(id, &copy);
        let is_moved = *placed.mailboxes != *copy.mailboxes;
        let reference = renamed.or(copy.reference.filter(|_| !is_moved || !self.names_by_mailbox(account)));
        let other = reference.as_ref().and_then(|name| self.servers.named(account, name));
        let mut copy = ServerCopy { reference, mailboxes: placed.mailboxes.into(), flags: placed.flags, ..copy };
        if let Some(other) = other.filter(|other| *other != id) {
            if let Some(theirs) = self.servers.copy(other) {
                copy = theirs.clone();
            }
            self.remove(other);
            self.passes_to(other, id);
        }
        self.servers.requests.remove(&id);
        self.keep_copy(account, id, copy);
        self.journal.messages.insert(id);
        self.show_over(id, waiting);
    }

    /// Whether `account`'s server calls a message by the mailbox it is in
    /// ([`Provider::names_by_mailbox`]).
    pub(super) fn names_by_mailbox(&self, account: AccountId) -> bool {
        self.account(account).is_some_and(|account| account.provider.names_by_mailbox())
    }

    /// Drops message `id`'s request, which its server won't make: it shows again what the server
    /// has, with what waits made over it.
    fn drop_request(&mut self, id: MessageId) {
        let was_out = !self.is_in_inbox(id);
        let waiting = self.waiting_change(id);
        if self.servers.requests.remove(&id).is_some() {
            self.journal.messages.insert(id);
        }
        self.show_over(id, waiting);
        if was_out {
            self.let_back_in(id);
        }
    }

    /// Whether message `id` lies in its account's Inbox.
    pub(super) fn is_in_inbox(&self, id: MessageId) -> bool {
        self.message(id).is_some_and(|message| self.lies_in(message, MailboxRole::Inbox))
    }

    /// Notes that what took message `id` out of its Inbox isn't done after all: back there, it is neither
    /// snoozed nor muted any more, as it never left.
    pub(super) fn let_back_in(&mut self, id: MessageId) {
        if self.is_in_inbox(id) {
            self.set_snooze(id, None);
            self.set_muted(id, false);
        }
    }

    /// The server's answer, at `now`, to deleting the message it calls `reference`.
    fn answer_doom(&mut self, call: &Call, reference: &RemoteRef, outcome: &Outcome, now: Timestamp) {
        let key = (call.account, reference.clone());
        let keeps_deleted = self.account(call.account).is_some_and(|account| account.provider.keeps_deleted());
        let Some(deletion) = self.servers.doomed.get_mut(&key) else { return };
        let Some(stage) = deletion.stage_mut() else { return };
        if !matches!(*stage, Stage::Asked { tries, .. } if tries == call.tries) {
            return;
        }
        match outcome {
            Outcome::Later => {
                step(stage, Event::Later(now));
            }
            Outcome::Done { .. } if keeps_deleted => *deletion = Deletion::Trashed { since: now },
            Outcome::Done { .. } | Outcome::Gone | Outcome::Elsewhere | Outcome::Refused => {
                self.servers.doomed.remove(&key);
            }
        }
        self.journal.doomed.insert(key);
    }

    /// A message deleted for good while a change of its was asked is deleted under the name the
    /// change gave it.
    fn rename_doom(&mut self, account: AccountId, old: &RemoteRef, new: &RemoteRef) {
        let old = (account, old.clone());
        let Some(deletion) = self.servers.doomed.remove(&old) else { return };
        let new = (account, new.clone());
        self.servers.doomed.insert(new.clone(), deletion);
        self.journal.doomed.extend([old, new]);
    }

    pub(super) fn requests_of(&self, account: AccountId) -> impl Iterator<Item = (MessageId, &Request)> {
        let of = move |id: &MessageId| self.messages.get(id).is_some_and(|m| m.account == account);
        self.servers.requests.iter().filter(move |(id, _)| of(id)).map(|(id, request)| (*id, request))
    }

    /// `account`'s requests its server can be asked: of messages it has a name for that Ore knows.
    fn askable(&self, account: AccountId) -> impl Iterator<Item = (MessageId, &Request)> {
        self.requests_of(account).filter(|(id, _)| self.has_name(*id))
    }

    /// `account`'s changes that wait, each since when, that no request or upload is ahead of, nor the
    /// server's name for the message.
    fn releasable(&self, account: AccountId) -> impl Iterator<Item = (MessageId, Timestamp)> {
        let is_free = |id| !self.servers.requests.contains_key(&id) && !self.awaits_upload(id) && self.has_name(id);
        self.waiting_of(account).filter(move |(id, _)| is_free(*id))
    }

    /// Whether Ore knows what message `id`'s server calls it.
    fn has_name(&self, id: MessageId) -> bool {
        self.servers.copy(id).is_some_and(|copy| copy.reference.is_some())
    }

    fn waiting_of(&self, account: AccountId) -> impl Iterator<Item = (MessageId, Timestamp)> {
        let of = move |id: &MessageId| self.messages.get(id).is_some_and(|m| m.account == account);
        self.servers.waiting.iter().filter(move |(id, _)| of(id)).map(|(id, since)| (*id, *since))
    }

    /// The names of `account`'s messages gone from here for good that its server may have still.
    pub(super) fn let_go(&self, account: AccountId) -> HashSet<RemoteRef> {
        self.doomed_of(account).map(|(key, _)| key.1.clone()).collect()
    }

    fn doomed_of(&self, account: AccountId) -> impl Iterator<Item = (&NameKey, &Deletion)> {
        self.servers.doomed.iter().filter(move |(key, _)| key.0 == account)
    }
}

/// What is due to be asked the same of an account's server, at the same try.
struct Alike {
    work: Work,
    /// The mailbox they are to be filed out of ([`Call::from`]).
    from: Option<RemoteMailboxId>,
    /// How many tries there were before.
    tries: u32,
    /// Of what it is to be asked, each with when it came due.
    asked: Vec<(Timestamp, Asked)>,
}

/// What a server is asked for one message's sake.
enum Asked {
    /// The request of this message.
    Change(MessageId),
    /// That the message of this name be deleted.
    Deletion(NameKey),
}

#[cfg(test)]
mod tests;
