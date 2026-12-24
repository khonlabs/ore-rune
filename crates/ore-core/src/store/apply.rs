//! Intents become placements: for each message, the mailboxes and flags the action leaves it with
//! in its own account. Every placement is worked out before any is made, so an intent that fails
//! for one message changes none. A synced message's server is asked to make the same change once
//! the hold is over ([`request`](crate::request)).

use jiff::Timestamp;

use super::sorting::Resort;
use crate::change::Change as Reversal;
use crate::{
    Account, Action, Flags, MailIntent, MailStore, Mailbox, MailboxId, MailboxRole, Message, MessageId, Organization,
    Placement, StoreError,
};

#[derive(Clone, Debug, PartialEq, Eq)]
struct Change {
    message: MessageId,
    before: Placement,
    after: Placement,
}

/// A message's snooze before and after an intent: snoozed by it, or its snooze ended by it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Resnooze {
    message: MessageId,
    before: Option<Timestamp>,
    after: Option<Timestamp>,
}

/// A message muted by an intent (`muted`), or its muting ended by it, and whether its conversation
/// was muted before.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Remute {
    message: MessageId,
    muted: bool,
    before: bool,
}

/// What it takes to put an applied intent back: each message's placement before and after it,
/// its snooze and its muting, and where the senders it sorted were sorted. Undoing takes back only
/// the intent's own change, so a flag set since an archive survives undoing the archive.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Undo {
    changes: Vec<Change>,
    snoozes: Vec<Resnooze>,
    mutes: Vec<Remute>,
    sorts: Vec<Resort>,
}

impl Undo {
    /// Whether the intent changed nothing there is to take back.
    pub fn is_empty(&self) -> bool {
        self.changes.is_empty() && self.snoozes.is_empty() && self.mutes.is_empty() && self.sorts.is_empty()
    }

    /// The messages the intent changed, each once: those it named of the senders it sorted too.
    pub fn messages(&self) -> impl Iterator<Item = MessageId> + '_ {
        let mut messages: Vec<MessageId> = Vec::new();
        let changed = self.changes.iter().map(|c| c.message);
        let placed = changed.chain(self.snoozes.iter().map(|s| s.message)).chain(self.mutes.iter().map(|m| m.message));
        for id in placed.chain(self.sorts.iter().flat_map(|sort| sort.messages.iter().copied())) {
            if !messages.contains(&id) {
                messages.push(id);
            }
        }
        messages.into_iter()
    }

    /// Takes in `more`, what takes back the same change where it went on mail that came later
    /// ([`MailStore::reach_brought`]): the two are taken back together.
    pub fn join(&mut self, more: Self) {
        let Self { changes, snoozes, mutes, sorts } = more;
        self.changes.extend(changes);
        self.snoozes.extend(snoozes);
        self.mutes.extend(mutes);
        self.sorts.extend(sorts);
    }
}

impl MailStore {
    /// Carries out `intent` on every message it names, at `now`. Asking for what is already true
    /// (reading a read message, archiving an archived one) changes nothing and succeeds. Returns
    /// what it takes to undo it; empty for [`Action::DeleteForever`], which can't be undone, and
    /// whose servers are asked at once.
    pub fn apply(&mut self, intent: &MailIntent, now: Timestamp) -> Result<Undo, StoreError> {
        if intent.action == Action::DeleteForever {
            self.delete_forever(&intent.messages, now);
            return Ok(Undo::default());
        }
        let changes = self.changes(intent, now)?;
        // Told by where each message lies before any of them moves.
        let snoozes = self.resnoozes(&intent.action, &intent.messages, now);
        for change in &changes {
            self.place(change.message, &change.after, now);
        }
        for snooze in &snoozes {
            self.set_snooze(snooze.message, snooze.after);
        }
        let mutes = self.remutes(&intent.action, &intent.messages);
        for mute in &mutes {
            self.set_muted(mute.message, mute.muted);
        }
        let sorts = self.resorts(&intent.action, &intent.messages);
        for sort in &sorts {
            self.set_sorted(sort.account, &sort.email, Some(sort.after));
        }
        Ok(Undo { changes, snoozes, mutes, sorts })
    }

    /// Deletes for good those of `messages` that lie in Trash or Junk, at `now`. The person is asked
    /// first, and what came of a message while they were outlives the answer: one put back, or kept by
    /// its server's word, stays, and one gone already is gone.
    fn delete_forever(&mut self, messages: &[MessageId], now: Timestamp) {
        for &id in messages {
            if self.message(id).is_some_and(|message| self.is_discarded(message)) {
                self.depart(id, now);
                self.remove(id);
            }
        }
    }

    /// Where each message `intent` names goes at `now`, those it leaves as they are left out.
    fn changes(&self, intent: &MailIntent, now: Timestamp) -> Result<Vec<Change>, StoreError> {
        let mut changes: Vec<Change> = Vec::new();
        for &id in &intent.messages {
            let message = self.message(id).ok_or(StoreError::UnknownMessage(id))?;
            let account = self.account(message.account).ok_or(StoreError::UnknownAccount(message.account))?;
            let before = Placement::of(message);
            let after = self.placement_after(&intent.action, message, account, now)?;
            if after != before && !changes.iter().any(|c| c.message == id) {
                changes.push(Change { message: id, before, after });
            }
        }
        Ok(changes)
    }

    /// Whether `intent` can be carried out at `now`, and would file or mark any of its messages anew.
    pub(super) fn would_change(&self, intent: &MailIntent, now: Timestamp) -> bool {
        self.changes(intent, now).is_ok_and(|changes| !changes.is_empty())
    }

    /// What `action` does to the snoozes of `messages` at `now`: Snooze snoozes each of them, and any
    /// other triage ends the snooze of those snoozed.
    fn resnoozes(&self, action: &Action, messages: &[MessageId], now: Timestamp) -> Vec<Resnooze> {
        let after = match action {
            Action::Snooze { until } => Some(*until),
            action if action.is_triage() => None,
            _ => return Vec::new(),
        };
        let mut snoozes: Vec<Resnooze> = Vec::new();
        for &message in messages {
            if after.is_some() && self.message(message).is_some_and(|m| self.is_own_outside_inbox(m, now)) {
                continue;
            }
            let before = self.snoozed_until(message);
            if before != after && !snoozes.iter().any(|s| s.message == message) {
                snoozes.push(Resnooze { message, before, after });
            }
        }
        snoozes
    }

    /// What `action` does to the muting of `messages`: Mute mutes each of them; unmuting ends the
    /// muting of every message of their conversations, which are muted while any message is.
    fn remutes(&self, action: &Action, messages: &[MessageId]) -> Vec<Remute> {
        let mut mutes: Vec<Remute> = Vec::new();
        match action {
            Action::Mute(true) => {
                for &message in messages {
                    if !self.mutes.contains(&message) && !mutes.iter().any(|m| m.message == message) {
                        mutes.push(Remute { message, muted: true, before: self.is_muted(message) });
                    }
                }
            }
            Action::Mute(false) => {
                for message in messages.iter().filter_map(|id| self.message(*id)) {
                    for &member in self.threads.members(message.thread).iter().chain([&message.id]) {
                        if self.mutes.contains(&member) && !mutes.iter().any(|m| m.message == member) {
                            mutes.push(Remute { message: member, muted: false, before: true });
                        }
                    }
                }
            }
            _ => {}
        }
        mutes
    }

    /// Takes back what an applied intent did, wherever it still holds, at `now`: a message moved
    /// again since stays where it is now, its snooze with it, and one deleted since stays gone. What
    /// was done to a message that gave way to another since is taken back of that one. A mailbox gone
    /// since is left out, and a message whose folder is gone stays where it is. Taken back before its
    /// server was asked, a change never reaches it; after, the server is asked to change it back.
    pub fn undo(&mut self, undo: &Undo, now: Timestamp) {
        let mut stays = Vec::new();
        for change in &undo.changes {
            let id = self.goes_on_as(change.message);
            let Some(message) = self.message(id) else { continue };
            let Some(account) = self.account(message.account) else { continue };
            let Some(back) = Reversal::between(&change.after, &change.before, account.organization) else { continue };
            let as_left = self.lies_as_left(message, &change.after, account);
            let refiles = back.refile.is_some();
            let back = back.within(|mailbox| as_left && self.check_filing(account.id, &[*mailbox]).is_ok());
            if refiles && back.as_ref().is_none_or(|back| back.refile.is_none()) {
                stays.push(id);
            }
            let stands = Placement::of(message);
            if let Some(placement) = back.map(|back| back.applied_to(&stands)).filter(|placement| *placement != stands)
            {
                self.place(id, &placement, now);
            }
        }
        for snooze in &undo.snoozes {
            let id = self.goes_on_as(snooze.message);
            if !stays.contains(&id) && self.message(id).is_some() && self.snoozed_until(id) == snooze.after {
                self.set_snooze(id, snooze.before);
            }
        }
        for mute in &undo.mutes {
            let id = self.goes_on_as(mute.message);
            if self.message(id).is_some() && self.mutes.contains(&id) == mute.muted {
                self.set_muted(id, !mute.muted);
            }
        }
        for mute in undo.mutes.iter().filter(|mute| !mute.before) {
            self.let_muted_in(self.goes_on_as(mute.message), now);
        }
        for sort in &undo.sorts {
            let account = self.account(sort.account);
            if account.and_then(|account| account.sorts(&sort.email)) == Some(sort.after) {
                self.set_sorted(sort.account, &sort.email, sort.before);
            }
        }
    }

    /// Whether `message` lies where a change that left it filed as `after` put it, for the change to
    /// be taken back. In folders, that is the one it is in. A label put on or taken off since is a
    /// change of its own, which leaves this one standing, unless the message was thrown away.
    fn lies_as_left(&self, message: &Message, after: &Placement, account: &Account) -> bool {
        match account.organization {
            Organization::Folders => *message.mailboxes == *after.mailboxes,
            Organization::Labels => {
                let thrown =
                    [MailboxRole::Trash, MailboxRole::Junk].map(|role| self.mailbox_with_role(account.id, role));
                thrown.into_iter().flatten().all(|m| after.mailboxes.contains(&m.id) || !message.is_filed_in(m.id))
            }
        }
    }

    /// Shows message `id` filed and flagged as `placement` says, changed so at `now`. Mail is only
    /// ever filed in its own account's mailboxes: whoever places it sees to that, and a placement
    /// that names any other would leave mail no list shows and no disk takes, so it moves nothing.
    pub(super) fn place(&mut self, id: MessageId, placement: &Placement, now: Timestamp) {
        let Some(message) = self.message(id) else { return };
        let filing = self.check_filing(message.account, &placement.mailboxes);
        debug_assert_eq!(filing, Ok(()), "mail is filed in mailboxes that are there");
        let mailboxes = if filing.is_ok() { &*placement.mailboxes } else { &*message.mailboxes };
        self.show_as(id, Placement { mailboxes: mailboxes.to_vec(), flags: placement.flags });
        self.changed_here(id, now);
    }

    /// Where `action`, at `now`, files and how it flags `message`, of `account`.
    pub(super) fn placement_after(
        &self,
        action: &Action,
        message: &Message,
        account: &Account,
        now: Timestamp,
    ) -> Result<Placement, StoreError> {
        let mut after = Placement::of(message);
        let labels = account.organization == Organization::Labels;
        let role = |role: MailboxRole| self.role_mailbox(account, role);
        match action {
            Action::MarkRead(read) => after.flags = after.flags.with(Flags::SEEN, *read),
            Action::Flag(flagged) => after.flags = after.flags.with(Flags::FLAGGED, *flagged),
            Action::MarkImportant(important) => {
                let label = role(MailboxRole::Important)?;
                after.mailboxes.retain(|m| *m != label);
                if *important {
                    after.mailboxes.push(label);
                }
            }
            // Sorting leaves mail where it is filed.
            Action::Mute(false) | Action::Sort(_) => {}
            // The person's own mail out of the Inbox, sent, to be sent or being written, has no inbox
            // to leave, and is no junk.
            Action::Archive | Action::Snooze { .. } | Action::Mute(true) | Action::MarkJunk
                if self.is_own_outside_inbox(message, now) => {}
            Action::Archive | Action::Snooze { .. } | Action::Mute(true) if labels => {
                if let Some(inbox) = self.mailbox_with_role(account.id, MailboxRole::Inbox) {
                    after.mailboxes.retain(|m| *m != inbox.id);
                }
            }
            Action::Archive | Action::Snooze { .. } | Action::Mute(true) => {
                after.mailboxes = vec![role(MailboxRole::Archive)?];
            }
            Action::Trash => after.mailboxes = self.discard(message, account, MailboxRole::Trash)?,
            Action::MarkJunk => after.mailboxes = self.discard(message, account, MailboxRole::Junk)?,
            Action::MoveToInbox => after.mailboxes = self.brought_back(message, account, now)?,
            Action::Move { to, from } => {
                let to = self.fileable(*to, message)?;
                if to.role != MailboxRole::Custom {
                    return Err(StoreError::NotMovedInto { mailbox: to.id, role: to.role });
                }
                if labels {
                    let out = [MailboxRole::Inbox, MailboxRole::Trash, MailboxRole::Junk];
                    let from = from.filter(|from| self.role(*from).is_some_and(MailboxRole::lets_mail_out));
                    after.mailboxes.retain(|m| !self.is_role(*m, &out) && Some(*m) != from);
                    after.mailboxes.push(to.id);
                } else {
                    after.mailboxes = vec![to.id];
                }
            }
            Action::Labels { add, remove } => {
                if !labels {
                    return Err(StoreError::NoLabels(account.id));
                }
                for &id in add.iter().chain(remove) {
                    self.fileable(id, message)?;
                }
                after.mailboxes.retain(|m| !remove.contains(m));
                after.mailboxes.extend(add);
            }
            // Deleting for good files mail nowhere.
            Action::DeleteForever => {}
        }
        after.mailboxes.sort_unstable();
        after.mailboxes.dedup();
        Ok(after)
    }

    /// Where Trash or Junk leaves a message: there alone in a folder; with labels, there besides
    /// the labels it keeps, out of Inbox and the other of the two.
    fn discard(&self, message: &Message, account: &Account, role: MailboxRole) -> Result<Vec<MailboxId>, StoreError> {
        let target = self.role_mailbox(account, role)?;
        if account.organization == Organization::Folders {
            return Ok(vec![target]);
        }
        let out = [MailboxRole::Inbox, MailboxRole::Trash, MailboxRole::Junk];
        let mut mailboxes: Vec<MailboxId> =
            message.mailboxes.iter().copied().filter(|m| !self.is_role(*m, &out)).collect();
        mailboxes.push(target);
        Ok(mailboxes)
    }

    /// Where Move to Inbox, at `now`, leaves a message: there alone in a folder; with labels, there
    /// besides the labels it keeps, out of Trash and Junk. The Inbox is for what came to the person:
    /// what they wrote stays in Sent or Drafts, or goes back there from Trash, where the rest of its
    /// conversation took it.
    fn brought_back(&self, message: &Message, account: &Account, now: Timestamp) -> Result<Vec<MailboxId>, StoreError> {
        let inbox = self.role_mailbox(account, MailboxRole::Inbox)?;
        let stays = self.is_own_outside_inbox(message, now);
        match account.organization {
            // What they sent themselves came as a copy of its own.
            Organization::Folders if stays => Ok(message.mailboxes.to_vec()),
            Organization::Folders => {
                let written = self.written_in(message, account).filter(|_| self.is_discarded(message));
                let kept = written.and_then(|role| self.mailbox_with_role(account.id, role));
                Ok(vec![kept.map_or(inbox, |mailbox| mailbox.id)])
            }
            Organization::Labels => {
                let thrown = [MailboxRole::Trash, MailboxRole::Junk];
                let mut mailboxes: Vec<MailboxId> =
                    message.mailboxes.iter().copied().filter(|m| !self.is_role(*m, &thrown)).collect();
                // What they sent themselves is the one message, sent and come to them.
                if !stays || goes_to(message, account) {
                    mailboxes.push(inbox);
                }
                Ok(mailboxes)
            }
        }
    }

    /// Where an account of folders keeps `message`, if the person wrote it to others or is writing it.
    fn written_in(&self, message: &Message, account: &Account) -> Option<MailboxRole> {
        if message.flags.contains(Flags::DRAFT) {
            Some(MailboxRole::Drafts)
        } else {
            (self.is_theirs(message) && !goes_to(message, account)).then_some(MailboxRole::Sent)
        }
    }

    fn role_mailbox(&self, account: &Account, role: MailboxRole) -> Result<MailboxId, StoreError> {
        self.mailbox_with_role(account.id, role)
            .map(|m| m.id)
            .ok_or(StoreError::NoMailboxWithRole { account: account.id, role })
    }

    /// `mailbox`, when `message` can be filed there: one of its own account's, and not one whose
    /// contents follow from the rest.
    fn fileable(&self, mailbox: MailboxId, message: &Message) -> Result<&Mailbox, StoreError> {
        let target = self.mailbox(mailbox).ok_or(StoreError::UnknownMailbox(mailbox))?;
        if target.account != message.account {
            return Err(StoreError::OtherAccount { mailbox, message: message.id });
        }
        if target.role.is_derived() {
            return Err(StoreError::Derived(mailbox));
        }
        Ok(target)
    }

    /// Whether `message` is the person's own, in Sent or Drafts or waiting on its server at `now` to
    /// go ([`scheduled_for`](Self::scheduled_for)), and neither in the Inbox too nor to come back to it:
    /// Archive, Snooze, Mute and Junk leave it where it is, as Gmail's do, so taking a conversation out
    /// of the Inbox never moves the person's replies or drafts of it.
    fn is_own_outside_inbox(&self, message: &Message, now: Timestamp) -> bool {
        let is_own = message.mailboxes.iter().any(|m| self.is_role(*m, &[MailboxRole::Sent, MailboxRole::Drafts]));
        is_own && !self.is_for_the_inbox(message) || self.scheduled_for(message, now).is_some()
    }

    /// Whether `message` is filed in a mailbox of `role`, whatever else it lies in.
    pub fn lies_in(&self, message: &Message, role: MailboxRole) -> bool {
        message.mailboxes.iter().any(|m| self.is_role(*m, &[role]))
    }

    fn is_role(&self, mailbox: MailboxId, roles: &[MailboxRole]) -> bool {
        self.mailbox(mailbox).is_some_and(|m| roles.contains(&m.role))
    }
}

/// Whether `message` goes to the person at `account` themself, whoever else it goes to.
fn goes_to(message: &Message, account: &Account) -> bool {
    [&message.to, &message.cc, &message.bcc].into_iter().any(|named| named.iter().any(|to| account.owns(&to.email)))
}
