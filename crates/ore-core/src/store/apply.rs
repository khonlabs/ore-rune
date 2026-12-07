//! Intents become placements: for each message, the mailboxes and flags the action leaves it with
//! in its own account. Every placement is worked out before any is made, so an intent that fails
//! for one message changes none. A synced message's server is asked to make the same change once
//! the hold is over ([`request`](crate::request)).

use jiff::Timestamp;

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

/// What it takes to put an applied intent back: each message's placement before and after it.
/// Undoing takes back only the intent's own change, so a flag set since an archive survives
/// undoing the archive.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Undo {
    changes: Vec<Change>,
}

impl Undo {
    /// Whether the intent changed nothing there is to take back.
    pub fn is_empty(&self) -> bool {
        self.changes.is_empty()
    }

    /// The messages the intent changed.
    pub fn messages(&self) -> impl Iterator<Item = MessageId> + '_ {
        self.changes.iter().map(|c| c.message)
    }
}

impl MailStore {
    /// Carries out `intent` on every message it names, at `now`. Asking for what is already true
    /// (reading a read message, archiving an archived one) changes nothing and succeeds. Returns
    /// what it takes to undo it; empty for [`Action::DeleteForever`], which can't be undone, and
    /// whose servers are asked at once.
    pub fn apply(&mut self, intent: &MailIntent, now: Timestamp) -> Result<Undo, StoreError> {
        let mut changes = Vec::new();
        for &id in &intent.messages {
            let message = self.message(id).ok_or(StoreError::UnknownMessage(id))?;
            let account = self.account(message.account).ok_or(StoreError::UnknownAccount(message.account))?;
            if intent.action == Action::DeleteForever {
                continue;
            }
            let before = Placement::of(message);
            let after = self.placement_after(&intent.action, message, account)?;
            if after != before && !changes.iter().any(|c: &Change| c.message == id) {
                changes.push(Change { message: id, before, after });
            }
        }
        if intent.action == Action::DeleteForever {
            for &id in &intent.messages {
                self.doom(id, now);
                self.remove(id);
            }
            return Ok(Undo::default());
        }
        for change in &changes {
            self.place(change.message, &change.after, now);
        }
        Ok(Undo { changes })
    }

    /// Takes back what an applied intent did, wherever it still holds, at `now`: a message moved
    /// again since stays where it is now, and one deleted since stays gone. Taken back before its
    /// server was asked, a change never reaches it; after, the server is asked to change it back.
    pub fn undo(&mut self, undo: &Undo, now: Timestamp) {
        for change in &undo.changes {
            let Some(message) = self.message(change.message) else { continue };
            let mut placement = Placement::of(message);
            if placement.mailboxes == change.after.mailboxes {
                placement.mailboxes = change.before.mailboxes.clone();
            }
            for flag in [Flags::SEEN, Flags::FLAGGED, Flags::ANSWERED, Flags::FORWARDED, Flags::DRAFT] {
                let (was, became) = (change.before.flags.contains(flag), change.after.flags.contains(flag));
                if was != became && placement.flags.contains(flag) == became {
                    placement.flags = placement.flags.with(flag, was);
                }
            }
            if placement != Placement::of(message) {
                self.place(change.message, &placement, now);
            }
        }
    }

    /// Shows message `id` filed and flagged as `placement` says, changed so at `now`.
    fn place(&mut self, id: MessageId, placement: &Placement, now: Timestamp) {
        let Some(message) = self.message(id) else { return };
        let mut message = message.clone();
        message.mailboxes = placement.mailboxes.clone();
        message.flags = placement.flags;
        self.put(message);
        self.changed_here(id, now);
    }

    fn placement_after(&self, action: &Action, message: &Message, account: &Account) -> Result<Placement, StoreError> {
        let mut after = Placement::of(message);
        let labels = account.organization == Organization::Labels;
        let role = |role: MailboxRole| self.role_mailbox(account, role);
        match action {
            Action::MarkRead(read) => after.flags = after.flags.with(Flags::SEEN, *read),
            Action::Flag(flagged) => after.flags = after.flags.with(Flags::FLAGGED, *flagged),
            Action::Archive if labels => {
                if let Some(inbox) = self.mailbox_with_role(account.id, MailboxRole::Inbox) {
                    after.mailboxes.retain(|m| *m != inbox.id);
                }
            }
            Action::Archive => after.mailboxes = vec![role(MailboxRole::Archive)?],
            Action::Trash => after.mailboxes = self.discard(message, account, MailboxRole::Trash)?,
            Action::MarkJunk => after.mailboxes = self.discard(message, account, MailboxRole::Junk)?,
            Action::MoveToInbox => {
                let inbox = role(MailboxRole::Inbox)?;
                if labels {
                    after.mailboxes.retain(|m| !self.is_role(*m, &[MailboxRole::Trash, MailboxRole::Junk]));
                    after.mailboxes.push(inbox);
                } else {
                    after.mailboxes = vec![inbox];
                }
            }
            Action::Move { to, from } => {
                let to = self.fileable(*to, message)?;
                if !to.role.takes_moved_mail() {
                    return Err(StoreError::NotMovedInto { mailbox: to.id, role: to.role });
                }
                if labels {
                    let out = [MailboxRole::Inbox, MailboxRole::Trash, MailboxRole::Junk];
                    after.mailboxes.retain(|m| !self.is_role(*m, &out) && Some(*m) != *from);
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

    fn is_role(&self, mailbox: MailboxId, roles: &[MailboxRole]) -> bool {
        self.mailbox(mailbox).is_some_and(|m| roles.contains(&m.role))
    }
}
