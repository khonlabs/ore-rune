//! What the person did to a conversation whole while its server had messages of it Ore lacked: each
//! kept, as a [`Deed`], until its server has said what it has of the conversation, and done to what
//! of it comes meanwhile ([`MailStore::do_deeds`]). Archived but for the messages Ore had yet to
//! hear of, a conversation would stay in the Inbox everywhere else; so a deed is saved with the
//! mail, and one its server couldn't be asked about before Ore closed is seen to when it opens
//! again. Whoever asks the servers says when one is over ([`MailStore::forget_deed`]).
//!
//! Moved back to the Inbox, a conversation is as if it had never been filed, and one of it that
//! comes in Trash or Junk went there on its own: each stays where its server has it.

use std::collections::BTreeMap;

use jiff::Timestamp;

use super::{MailStore, Seen, StoreError, Undo};
use crate::{AccountId, Action, MailIntent, MessageId, ThreadId};

/// Names a [`Deed`]: each comes after those done before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DeedId(pub u64);

/// Something the person did to a conversation whole.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Deed {
    pub account: AccountId,
    /// The message of the conversation they did it to, which finds it again while it is here.
    pub message: MessageId,
    pub action: Action,
    /// What they had seen of the conversation then: it is done to no other message of it.
    pub seen: Seen,
}

/// The deeds not over yet.
#[derive(Clone, Debug, Default)]
pub(super) struct Deeds {
    pub(super) kept: BTreeMap<DeedId, Deed>,
    /// The last id one was given.
    last: u64,
}

impl Deed {
    /// Whether nothing is left of it to do at `now`: a snooze that ended meanwhile.
    fn is_over(&self, now: Timestamp) -> bool {
        matches!(self.action, Action::Snooze { until } if until <= now)
    }
}

impl MailStore {
    /// Keeps that the person did `action` at `at` to the conversation of `message` whole, to be done
    /// to what comes of it. None when `message` isn't here.
    pub fn note_deed(&mut self, message: MessageId, action: Action, at: Timestamp) -> Option<DeedId> {
        let (account, thread) = self.message(message).map(|message| (message.account, message.thread))?;
        self.deeds.last += 1;
        let id = DeedId(self.deeds.last);
        self.deeds.kept.insert(id, Deed { account, message, action, seen: self.seen_of(thread, at) });
        self.journal.deeds.insert(id);
        Some(id)
    }

    /// The deeds not over yet, in the order they were done.
    pub fn deeds(&self) -> impl Iterator<Item = (DeedId, &Deed)> {
        self.deeds.kept.iter().map(|(&id, deed)| (id, deed))
    }

    /// Deed `id`, until it is over.
    pub fn deed(&self, id: DeedId) -> Option<&Deed> {
        self.deeds.kept.get(&id)
    }

    /// The message the conversation deed `id` was done to is found by now: the one it was done to, or,
    /// that one gone, another of those that were here then, under another name maybe where its
    /// server named it anew as it moved it. None when none of them is here.
    pub fn done_to(&self, id: DeedId) -> Option<MessageId> {
        let deed = self.deed(id)?;
        let here = self.message(deed.message).map(|message| message.id);
        here.or_else(|| {
            deed.seen.held.iter().find_map(|name| self.identified(deed.account, name).next()).map(|message| message.id)
        })
    }

    /// Does to `brought`, messages that came of one conversation, what `deeds` did to it before they
    /// came, oldest first, at `now`: as far as each goes on them ([`reach_brought`](Self::reach_brought)).
    /// None of what filed the conversation before it was last moved back to the Inbox is done. What
    /// takes back each that changed any of them.
    pub fn do_deeds(
        &mut self,
        deeds: impl IntoIterator<Item = DeedId>,
        brought: &[MessageId],
        now: Timestamp,
    ) -> Vec<(DeedId, Undo)> {
        let mut deeds: Vec<(DeedId, Deed)> =
            deeds.into_iter().filter_map(|id| Some((id, self.deed(id)?.clone()))).collect();
        deeds.sort_unstable_by_key(|(id, _)| *id);
        let back = deeds.iter().rposition(|(_, deed)| deed.action == Action::MoveToInbox);
        let mut done = Vec::new();
        for (place, (id, deed)) in deeds.into_iter().enumerate() {
            let is_undone = deed.action.is_triage() && back.is_some_and(|back| place <= back);
            if is_undone || deed.is_over(now) {
                continue;
            }
            let reached = self.reach_brought(&deed.action, brought, &deed.seen);
            // It fails only where the mailbox it goes to is gone since, and then they stay as they came.
            if let Ok(undo) = self.apply(&MailIntent::new(deed.action, reached), now)
                && !undo.is_empty()
            {
                done.push((id, undo));
            }
        }
        done
    }

    /// Deed `id` is over: taken back, or done to all there is of its conversation.
    pub fn forget_deed(&mut self, id: DeedId) {
        if self.deeds.kept.remove(&id).is_some() {
            self.journal.deeds.insert(id);
        }
    }

    /// Forgets that conversation `thread` was snoozed: back in the inbox before its time, it leaves
    /// what comes of it there too.
    pub(super) fn forget_snoozed(&mut self, thread: ThreadId) {
        let snoozed = self.deeds().filter(|(_, deed)| matches!(deed.action, Action::Snooze { .. })).map(|(id, _)| id);
        let its = |id: &DeedId| {
            self.done_to(*id).and_then(|message| self.message(message)).is_some_and(|message| message.thread == thread)
        };
        for id in snoozed.filter(its).collect::<Vec<DeedId>>() {
            self.forget_deed(id);
        }
    }

    /// Keeps `deed` as it was saved.
    pub(super) fn restore_deed(&mut self, id: DeedId, deed: Deed) -> Result<(), StoreError> {
        if self.account(deed.account).is_none() {
            return Err(StoreError::UnknownAccount(deed.account));
        }
        self.deeds.last = self.deeds.last.max(id.0);
        self.deeds.kept.insert(id, deed);
        Ok(())
    }
}

impl Deeds {
    /// Forgets the deeds done to `account`'s conversations. Which they were.
    pub(super) fn forget_account(&mut self, account: AccountId) -> Vec<DeedId> {
        self.kept.extract_if(.., |_, deed| deed.account == account).map(|(id, _)| id).collect()
    }
}

#[cfg(test)]
mod tests;
