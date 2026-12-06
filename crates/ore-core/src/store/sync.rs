//! What each account's server reports changed, applied. A change set is taken whole or not at
//! all: every mailbox it names is found before anything changes, so one the server hasn't listed
//! refuses the set and leaves the store as it was. What the server says stands over what the store
//! held, but for what the server is yet to be asked, which stays made over it
//! ([`request`](crate::request)): a message deleted for good here stays gone. A message known here
//! alone, such as a draft written here, has no name on a server, so no change set reaches it, but
//! for the copy Sent keeps of a message sent: once the server's copy comes, known by its Message-ID,
//! it takes that one's place, and its body comes from the server.

use std::collections::{HashMap, HashSet};

use crate::{
    AccountId, Applied, ChangeSet, Header, MailStore, Mailbox, MailboxId, Message, MessageId, NewMessage, Progress,
    RemoteMailboxId, RemoteRef, ServerCopy, StoreError, SyncCursor, SyncScope, SyncState,
};

use super::{filing, message_id};

impl MailStore {
    /// Message `id`'s copy on its server, when it is synced.
    pub fn server_copy(&self, id: MessageId) -> Option<&ServerCopy> {
        self.servers.copy(id)
    }

    /// The message `account`'s server calls `reference`, when it is here.
    pub fn message_named(&self, account: AccountId, reference: &RemoteRef) -> Option<MessageId> {
        self.servers.named(account, reference)
    }

    /// `account`'s mailbox its server calls `remote`.
    pub fn mailbox_named(&self, account: AccountId, remote: &RemoteMailboxId) -> Option<&Mailbox> {
        self.mailboxes_of(account).find(|m| m.remote.as_ref() == Some(remote))
    }

    /// What the next sync of `account`'s `scope` starts from: how far the scope has been read,
    /// and the messages it holds here.
    pub fn sync_state(&self, account: AccountId, scope: &SyncScope) -> SyncState {
        let progress = self.servers.progress(account, scope).cloned().unwrap_or_default();
        let filed_in = match scope {
            SyncScope::Account => None,
            SyncScope::Mailbox(remote) => match self.mailbox_named(account, remote) {
                Some(mailbox) => Some(mailbox.id),
                None => return SyncState { progress, known: HashSet::new() },
            },
        };
        let known = self
            .servers
            .of(account)
            .filter(|(_, copy)| filed_in.is_none_or(|mailbox| copy.mailboxes.binary_search(&mailbox).is_ok()))
            .map(|(_, copy)| copy.reference.clone())
            .collect();
        SyncState { progress, known }
    }

    /// Applies what `account`'s server reports changed in one scope. A change set naming a
    /// mailbox the server hasn't listed is refused whole: the mailboxes are to be listed again
    /// ([`replace_mailboxes`](Self::replace_mailboxes)) and the changes asked for again.
    pub fn apply_changes(&mut self, account: AccountId, changes: ChangeSet) -> Result<Applied, StoreError> {
        if self.account(account).is_none() {
            return Err(StoreError::UnknownAccount(account));
        }
        let names = Names::of(self, account);
        let scope_mailbox = match &changes.scope {
            SyncScope::Account => None,
            SyncScope::Mailbox(remote) => Some(names.mailbox(remote)?.0),
        };
        let upserts: Vec<(Vec<MailboxId>, Header)> = changes
            .upserts
            .into_iter()
            .map(|header| Ok((names.filing(&header.mailboxes)?, header)))
            .collect::<Result<_, StoreError>>()?;
        let placements: Vec<(RemoteRef, Vec<MailboxId>)> = changes
            .placements
            .into_iter()
            .map(|(reference, mailboxes)| Ok((reference, names.filing(&mailboxes)?)))
            .collect::<Result<_, StoreError>>()?;

        // Every mailbox named is known: nothing refuses from here on.
        if changes.reset {
            self.forget_scope(account, &changes.scope, scope_mailbox);
        }
        let mut arrived = Vec::new();
        for (mailboxes, header) in upserts {
            if self.is_doomed(account, &header.reference) {
                continue;
            }
            if self.servers.named(account, &header.reference).is_none() {
                arrived.push(header.reference.clone());
            }
            self.upsert(account, header, mailboxes);
        }
        for (reference, mailboxes) in placements {
            self.restate(account, &reference, |copy| copy.mailboxes = mailboxes);
        }
        for (reference, flags) in changes.flags {
            self.restate(account, &reference, |copy| copy.flags = flags);
        }
        for reference in &changes.vanished {
            if let Some(id) = self.servers.named(account, reference) {
                self.remove(id);
            }
            self.undoom(account, reference);
        }
        self.advance(account, changes.scope, changes.cursor, changes.reached_end);
        let inserted = arrived.iter().filter_map(|reference| self.servers.named(account, reference)).collect();
        Ok(Applied { inserted })
    }

    /// Takes `header` as the message its server calls by its name, filed in `mailboxes`: in place
    /// of the message of that name here, or of the one filed here first it is the server's copy of.
    fn upsert(&mut self, account: AccountId, header: Header, mailboxes: Vec<MailboxId>) {
        let copy =
            ServerCopy { reference: header.reference.clone(), mailboxes: mailboxes.clone(), flags: header.flags };
        let new = arriving(account, header, mailboxes);
        let known = self.servers.named(account, &copy.reference);
        match known.and_then(|id| self.messages.get(&id)) {
            Some(message) if says_the_same(message, &new) => {
                let id = message.id;
                if message.preview != new.preview {
                    let message = Message { preview: new.preview, ..message.clone() };
                    self.put(message);
                }
                self.show_server_state(account, id, copy);
            }
            _ => {
                // The message of that name changed beyond what changes on a server, or this is
                // the server's copy of one filed here first: either gives way to the server's.
                if let Some(stale) = known.or_else(|| self.filed_here_first(account, &new)) {
                    self.remove(stale);
                }
                let id = MessageId(self.next_message + 1);
                self.insert_checked(id, new);
                self.keep_copy(account, id, copy);
            }
        }
    }

    /// The message of `account` that `new` is the server's copy of, filed here before the server
    /// had it: the copy of a message sent that Sent keeps. It has `new`'s Message-ID and is here
    /// alone, with no copy on a server; a draft of Ore's has no Message-ID, so it is never one.
    fn filed_here_first(&self, account: AccountId, new: &NewMessage) -> Option<MessageId> {
        let message_id = message_id(new.message_id.clone())?;
        self.threads.conversation_naming(account, &message_id).iter().copied().find(|&id| {
            self.servers.copy(id).is_none()
                && self.messages.get(&id).is_some_and(|m| m.message_id.as_deref() == Some(&message_id))
        })
    }

    /// Changes the server's copy of the message it calls `reference` as `change` says, and shows
    /// the message so. A message that isn't here is left to come whole.
    fn restate(&mut self, account: AccountId, reference: &RemoteRef, change: impl FnOnce(&mut ServerCopy)) {
        let Some(id) = self.servers.named(account, reference) else { return };
        let Some(mut copy) = self.servers.copy(id).cloned() else { return };
        change(&mut copy);
        copy.mailboxes = filing(copy.mailboxes);
        self.show_server_state(account, id, copy);
    }

    /// Takes `copy` as message `id`'s state on its server, and shows the message filed and
    /// flagged as the server has it, with what the server is yet to be asked made over it.
    fn show_server_state(&mut self, account: AccountId, id: MessageId, copy: ServerCopy) {
        let waiting = self.waiting_change(id);
        self.keep_copy(account, id, copy);
        self.show_over(id, waiting);
    }

    /// Keeps `copy` as message `id`'s, for whatever saves the store to write.
    pub(super) fn keep_copy(&mut self, account: AccountId, id: MessageId, copy: ServerCopy) {
        if self.servers.keep(account, id, copy) {
            self.journal.messages.insert(id);
        }
    }

    /// Forgets every message `scope` held, and how far it was read: its names went stale. The
    /// whole account's scope takes each of its mailboxes' with it.
    fn forget_scope(&mut self, account: AccountId, scope: &SyncScope, mailbox: Option<MailboxId>) {
        let stale: Vec<MessageId> = self
            .servers
            .of(account)
            .filter(|(_, copy)| mailbox.is_none_or(|mailbox| copy.mailboxes.binary_search(&mailbox).is_ok()))
            .map(|(id, _)| id)
            .collect();
        for id in stale {
            self.remove(id);
        }
        let forgotten = self
            .servers
            .forget_progress(|(of, read)| *of == account && (*scope == SyncScope::Account || read == scope));
        self.journal.progress.extend(forgotten);
    }

    /// Notes how far `scope` has now been read.
    fn advance(&mut self, account: AccountId, scope: SyncScope, cursor: Option<SyncCursor>, reached_end: bool) {
        let was = self.servers.progress(account, &scope).cloned().unwrap_or_default();
        let now =
            Progress { cursor: cursor.or_else(|| was.cursor.clone()), reached_end: was.reached_end || reached_end };
        if now != was {
            self.servers.set_progress(account, scope.clone(), now);
            self.journal.progress.insert((account, scope));
        }
    }

    /// Takes back message `id`'s copy on its server as it was saved.
    pub(super) fn restore_copy(&mut self, id: MessageId, copy: ServerCopy) -> Result<(), StoreError> {
        let account = self.messages.get(&id).ok_or(StoreError::UnknownMessage(id))?.account;
        self.check_filing(account, &copy.mailboxes)?;
        if self.servers.named(account, &copy.reference).is_some_and(|other| other != id) {
            return Err(StoreError::DuplicateRemoteRef { account, reference: copy.reference });
        }
        let copy = ServerCopy { mailboxes: filing(copy.mailboxes), ..copy };
        self.servers.keep(account, id, copy);
        Ok(())
    }

    /// Takes back how far `account`'s `scope` had been read, as it was saved.
    pub(super) fn restore_progress(
        &mut self,
        account: AccountId,
        scope: SyncScope,
        progress: Progress,
    ) -> Result<(), StoreError> {
        if self.account(account).is_none() {
            return Err(StoreError::UnknownAccount(account));
        }
        if let SyncScope::Mailbox(remote) = &scope
            && self.mailbox_named(account, remote).is_none()
        {
            return Err(StoreError::UnknownRemoteMailbox { account, mailbox: remote.clone() });
        }
        self.servers.set_progress(account, scope, progress);
        Ok(())
    }
}

/// An account's mailboxes by their names on its server.
struct Names {
    account: AccountId,
    mailboxes: HashMap<RemoteMailboxId, (MailboxId, bool)>,
}

impl Names {
    fn of(store: &MailStore, account: AccountId) -> Self {
        let mailboxes = store
            .mailboxes_of(account)
            .filter_map(|m| Some((m.remote.clone()?, (m.id, m.role.is_derived()))))
            .collect();
        Self { account, mailboxes }
    }

    /// The mailbox the server calls `remote`, and whether its contents follow from the rest.
    fn mailbox(&self, remote: &RemoteMailboxId) -> Result<(MailboxId, bool), StoreError> {
        self.mailboxes
            .get(remote)
            .copied()
            .ok_or_else(|| StoreError::UnknownRemoteMailbox { account: self.account, mailbox: remote.clone() })
    }

    /// Where a message the server files in `remote` is filed here. A mailbox whose contents
    /// follow from the rest is left out: nothing is filed there.
    fn filing(&self, remote: &[RemoteMailboxId]) -> Result<Vec<MailboxId>, StoreError> {
        let mut mailboxes = Vec::with_capacity(remote.len());
        for name in remote {
            let (mailbox, derived) = self.mailbox(name)?;
            if !derived {
                mailboxes.push(mailbox);
            }
        }
        Ok(filing(mailboxes))
    }
}

/// `header` as a message arriving in `account`, filed in `mailboxes`.
fn arriving(account: AccountId, header: Header, mailboxes: Vec<MailboxId>) -> NewMessage {
    NewMessage {
        account,
        mailboxes,
        from: header.from,
        to: header.to,
        cc: header.cc,
        bcc: header.bcc,
        reply_to: header.reply_to,
        subject: header.subject,
        preview: header.preview,
        received: header.received,
        flags: header.flags,
        message_id: header.message_id,
        in_reply_to: header.in_reply_to,
        references: header.references,
        thread_hint: header.thread_hint,
        attachments: header.attachments,
    }
}

/// Whether `message` is the message `new` describes: all it says is the same. Its filing, flags
/// and preview may differ, as they change on a server while the message stays itself.
fn says_the_same(message: &Message, new: &NewMessage) -> bool {
    message.from == new.from
        && message.to == new.to
        && message.cc == new.cc
        && message.bcc == new.bcc
        && message.reply_to == new.reply_to
        && message.subject == new.subject
        && message.received == new.received
        && message.message_id == message_id(new.message_id.clone())
        && message.in_reply_to == new.in_reply_to
        && message.references == new.references
        && message.thread_hint == new.thread_hint
        && message.attachments == new.attachments
}

#[cfg(test)]
pub(super) mod tests;
