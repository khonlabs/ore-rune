//! Mail whose name on its server Ore doesn't know. An IMAP server calls a message by the mailbox it is in
//! ([`Provider::names_by_mailbox`](crate::Provider::names_by_mailbox)): moved, it has another name where it
//! went, which not every server says, and none does whose answer was lost; and one that numbers a mailbox
//! anew ([`ChangeSet::reset`](crate::ChangeSet::reset)) calls each message of it otherwise.
//!
//! Such a message stays here as it is, its copy without a name ([`ServerCopy::reference`]), and is sought in
//! the mailbox it is in there. What the server lists in it that says the same ([`Likeness`]) is that
//! message, whichever change set brings it, and has its name from then on: it keeps its place here, its
//! body and its snooze, and what the person did to it meanwhile goes to its server, which can be asked
//! nothing of what has no name. Once the mailbox was read through without it
//! ([`ChangeSet::is_through`](crate::ChangeSet::is_through)), it isn't there: its server has it no more.
//!
//! One deleted for good here before its name was known is sought as well ([`SoughtDeletion`]), in each
//! mailbox it may be in, for its server to delete it under the name it lists it by.
//!
//! A message being moved, by a try whose answer Ore lacks, is in one mailbox or the other. What the server
//! lists where it was to go that says the same may be it, and it is here already: that is passed over, for
//! what the next try finds to say, and listed again after ([`SyncState::sought`]).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use jiff::Timestamp;

use crate::{
    AccountId, Deletion, Header, Likeness, MailStore, MailboxId, MessageId, Outcome, Refile, RemoteRef, ServerCopy,
    Stage, StoreError, SyncScope,
};

use super::journal::SoughtKey;

/// A message deleted for good here whose name on its server Ore doesn't know: it is to be deleted there
/// once it is listed in a mailbox it may be in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SoughtDeletion {
    pub account: AccountId,
    /// What it is known by.
    pub likeness: Likeness,
    /// What its server called it where it was being moved from, that move yet to be answered.
    pub was: Option<RemoteRef>,
    /// When it was deleted here.
    pub since: Timestamp,
}

/// The messages here that what a change set brings may be, though its server calls them otherwise than Ore
/// does.
pub(super) struct Adrift<'c> {
    /// The names the set says are gone.
    pub vanished: HashSet<&'c RemoteRef>,
    /// Those that came to the person when any of what the set brings did, by when: a new name of one is told
    /// by what it says, held to these few alone, however many a mailbox numbered anew has.
    came: HashMap<Timestamp, Vec<MessageId>>,
    /// The drafts written here among them, whose copies are told by the drafts' ids.
    drafts: Vec<MessageId>,
}

/// What a message a server lists under a name new to Ore is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Found {
    /// This one, which has another name now than Ore knew.
    Is(MessageId),
    /// Perhaps one that was to be moved there: the next try tells.
    MayBe,
    /// The one that was deleted for good here as this message, sought in this mailbox.
    Deleted(SoughtKey),
}

impl MailStore {
    /// What message `id`'s server has it by, for whoever asks for it beside sync: none for one known here
    /// alone, while Ore doesn't know the name, and while the server is asked to move it, by when it may
    /// have another.
    pub fn name_there(&self, id: MessageId) -> Option<&RemoteRef> {
        let account = self.message(id)?.account;
        let request = self.servers.requests.get(&id).filter(|request| matches!(request.stage, Stage::Asked { .. }));
        let is_moving = request.is_some_and(|request| request.change.refile.is_some());
        let copy = self.servers.copy(id).filter(|_| !is_moving || !self.names_by_mailbox(account))?;
        copy.reference.as_ref()
    }

    /// How many of `account`'s messages are sought in each mailbox its server is read by, those that are.
    pub fn sought(&self, account: AccountId) -> BTreeMap<SyncScope, usize> {
        let mut sought = BTreeMap::new();
        for mailbox in self.sought_in(account) {
            if let Some(remote) = self.mailbox(mailbox).and_then(|mailbox| mailbox.remote.clone()) {
                *sought.entry(SyncScope::Mailbox(remote)).or_default() += 1;
            }
        }
        sought
    }

    /// How many of `account`'s messages are, or may be, in `mailbox` under names Ore doesn't know.
    pub(super) fn sought_there(&self, account: AccountId, mailbox: MailboxId) -> usize {
        let moving = self.requests_of(account).filter_map(|(id, _)| self.may_have_gone_to(account, id));
        self.sought_in(account).chain(moving).filter(|sought| *sought == mailbox).count()
    }

    /// The mailboxes `account`'s messages are sought in, one for each message.
    fn sought_in(&self, account: AccountId) -> impl Iterator<Item = MailboxId> {
        let nameless = self.servers.nameless(account).filter_map(|id| self.servers.copy(id)?.mailboxes.first());
        let deleted = self.servers.sought.iter().filter(move |(_, sought)| sought.account == account);
        nameless.copied().chain(deleted.map(|((_, mailbox), _)| *mailbox))
    }

    /// The messages of `account` that a change set which says `vanished` are gone may bring by other names,
    /// it bringing mail received at `times`.
    pub(super) fn adrift<'c>(
        &self,
        account: AccountId,
        vanished: &'c [RemoteRef],
        times: impl Iterator<Item = Timestamp>,
    ) -> Adrift<'c> {
        let is_draft = |id: &MessageId| self.drafts.contains_key(id);
        let gone = vanished.iter().filter_map(|name| self.servers.named(account, name)).filter(|id| !is_draft(id));
        let moving = self.requests_of(account).map(|(id, _)| id);
        let moving = moving.filter(|id| self.may_have_gone_to(account, *id).is_some());
        let came = times.map(|time| (time, Vec::new())).collect();
        let mut adrift = Adrift { vanished: vanished.iter().collect(), came, drafts: Vec::new() };
        for id in gone.chain(self.servers.nameless(account)).chain(moving) {
            match self.messages.get(&id) {
                _ if is_draft(&id) => adrift.drafts.push(id),
                Some(message) => adrift.came.get_mut(&message.received).into_iter().for_each(|came| came.push(id)),
                None => {}
            }
        }
        adrift
    }

    /// What `header`, which `account`'s server files in `mailboxes`, is of the messages `adrift` and those
    /// deleted here before their names were known: none for one of a name Ore knows, and one new to it. A
    /// message that is here goes before one that was.
    pub(super) fn found(
        &self,
        account: AccountId,
        header: &Header,
        mailboxes: &[MailboxId],
        adrift: &Adrift<'_>,
    ) -> Option<Found> {
        let is_known = self.servers.named(account, &header.reference).is_some();
        let came = adrift.came.get(&header.received).map_or(&[][..], Vec::as_slice);
        if is_known || came.is_empty() && adrift.drafts.is_empty() && self.servers.sought.is_empty() {
            return None;
        }
        let likeness = Likeness::of_header(header);
        let came = came.iter().copied();
        let came = came.filter(|id| self.messages.get(id).is_some_and(|message| Likeness::of(message) == likeness));
        let is_its_copy = |id: &MessageId| header.draft_id.as_ref() == self.drafts.get(id).map(|draft| &draft.id);
        let drafts = adrift.drafts.iter().copied().filter(is_its_copy);
        let alike: Vec<MessageId> = came.chain(drafts).collect();

        // One that has its new name already is no other's.
        let is_it = |id: &MessageId| {
            self.servers.copy(*id).is_some_and(|copy| match &copy.reference {
                Some(name) => adrift.vanished.contains(name) && !self.drafts.contains_key(id),
                None => *copy.mailboxes == *mailboxes,
            })
        };
        if let Some(id) = alike.iter().copied().find(is_it) {
            return Some(Found::Is(id));
        }
        let went_there = |id| self.may_have_gone_to(account, id).is_some_and(|to| *mailboxes == [to]);
        if alike.into_iter().any(went_there) {
            return Some(Found::MayBe);
        }
        let of_draft = header.draft_id.as_ref().map(Likeness::of_draft);
        let deleted = self.servers.sought.iter().find(|((_, mailbox), sought)| {
            let is_like = sought.likeness == likeness || Some(&sought.likeness) == of_draft.as_ref();
            is_like && sought.account == account && mailboxes.contains(mailbox)
        });
        deleted.map(|(key, _)| Found::Deleted(*key))
    }

    /// Has the message deleted for good here that was sought as `key` deleted from `account`'s server by
    /// the name `reference`, which it was found under.
    pub(super) fn doom_found(&mut self, account: AccountId, key: SoughtKey, reference: RemoteRef) {
        if let Some(SoughtDeletion { since, .. }) = self.servers.sought.remove(&key) {
            self.journal.sought.insert(key);
            self.doom_named(account, reference, Deletion::first(since));
        }
    }

    /// `account`'s `mailbox` was read through, all it brought taken in: what is sought there still isn't
    /// there.
    pub(super) fn end_search(&mut self, account: AccountId, mailbox: MailboxId) {
        let is_there = |copy: &ServerCopy| copy.mailboxes.contains(&mailbox);
        let nameless = self.servers.nameless(account);
        let lost: Vec<MessageId> = nameless.filter(|id| self.servers.copy(*id).is_some_and(is_there)).collect();
        for id in lost {
            self.copy_gone(account, id);
        }
        self.forget_sought(|(_, sought_in), _| *sought_in == mailbox);
    }

    /// `account`'s server answered, by `outcome`, what it was asked at the try `tries` to change of the
    /// message it calls `was`: where that tells what became of one deleted for good here meanwhile, it is
    /// sought no more.
    pub(super) fn settle_sought(&mut self, account: AccountId, was: &RemoteRef, outcome: &Outcome, tries: u32) {
        let tells = match outcome {
            Outcome::Done { renamed } => renamed.iter().any(|(old, _)| old == was),
            Outcome::Gone => tries <= 1,
            Outcome::Refused => true,
            Outcome::Later | Outcome::Elsewhere => false,
        };
        if tells {
            self.forget_sought(|_, sought| sought.account == account && sought.was.as_ref() == Some(was));
        }
    }

    /// Forgets the messages deleted for good here that `forgotten` picks: their servers have them no more.
    pub(super) fn forget_sought(&mut self, forgotten: impl Fn(&SoughtKey, &SoughtDeletion) -> bool) {
        let over = self.servers.sought.extract_if(.., |key, sought| forgotten(key, sought));
        self.journal.sought.extend(over.map(|(key, _)| key));
    }

    /// `account`'s server calls message `id` by another name than Ore knew, and didn't say which.
    pub(super) fn lose_name(&mut self, account: AccountId, id: MessageId) {
        if let Some(copy) = self.servers.copy(id).cloned() {
            self.keep_copy(account, id, ServerCopy { reference: None, ..copy });
        }
    }

    /// Has the copy of message `id`, which is to go from here, go from its server too, as `deletion` says:
    /// by the name Ore knows it by, and where it has, or may have, another since, by the one it is found
    /// under.
    pub(super) fn delete_copy(&mut self, id: MessageId, deletion: Deletion) {
        let (Some(message), Some(copy)) = (self.messages.get(&id), self.servers.copy(id)) else { return };
        let (account, reference) = (message.account, copy.reference.clone());
        let nameless_in = copy.mailboxes.first().copied().filter(|_| reference.is_none());
        let may_be_in: BTreeSet<MailboxId> =
            nameless_in.into_iter().chain(self.may_have_gone_to(account, id)).collect();
        if let Some(since) = deletion.stage().and_then(|stage| stage.due()) {
            let likeness = self.drafts.get(&id).map(|draft| Likeness::of_draft(&draft.id));
            let likeness = likeness.unwrap_or_else(|| Likeness::of(message));
            let sought = SoughtDeletion { account, likeness, was: reference.clone(), since };
            for key in may_be_in.into_iter().map(|mailbox| (id, mailbox)) {
                self.servers.sought.insert(key, sought.clone());
                self.journal.sought.insert(key);
            }
        }
        if let Some(reference) = reference {
            self.doom_named(account, reference, deletion);
        }
    }

    /// The mailbox `account`'s message `id` may have been moved to at Ore's asking, no answer having said
    /// so, on a server that names it anew there.
    pub(super) fn may_have_gone_to(&self, account: AccountId, id: MessageId) -> Option<MailboxId> {
        let request = self.servers.requests.get(&id).filter(|request| request.stage.tries() > 0)?;
        match &request.change.refile {
            Some(Refile::To(to)) if self.names_by_mailbox(account) => to.first().copied(),
            _ => None,
        }
    }

    /// Whether `account`'s message `id`, which its server no longer has where it was, was moved from there
    /// at Ore's asking, for all that is known.
    pub(super) fn may_have_moved(&self, account: AccountId, id: MessageId) -> bool {
        let may_be_done = self.servers.requests.get(&id).is_some_and(|request| request.stage.may_be_done());
        may_be_done && self.may_have_gone_to(account, id).is_some()
    }

    /// Takes back a message deleted for good here that was sought as `key`, as it was saved.
    pub(super) fn restore_sought(&mut self, key: SoughtKey, sought: SoughtDeletion) -> Result<(), StoreError> {
        if self.account(sought.account).is_none() {
            return Err(StoreError::UnknownAccount(sought.account));
        }
        self.check_filing(sought.account, &[key.1])?;
        self.servers.sought.insert(key, sought);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
