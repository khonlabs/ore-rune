//! What each account's server reports changed, applied. A change set is taken whole or not at
//! all: every mailbox it names is found before anything changes, so one the server hasn't listed
//! refuses the set and leaves the store as it was. What the server says stands over what the store
//! held, but for what the server is yet to be asked, which stays made over it
//! ([`request`](crate::request)): a message deleted for good here stays gone. A message known here
//! alone has no name on a server, so no change set reaches it, but for the stand-in filed for a
//! message sent: once the server's copy comes, it takes that one's place, and its body comes from
//! the server ([`standing_in`](super::standing_in)).
//!
//! A draft written here is the one to keep while its upload waits ([`uploads`](super::uploads)),
//! and its server's copy, known by the draft's id, is no more than that: it changes how the draft
//! is filed and flagged, never what it says. Another copy of it in Drafts is one an upload in doubt
//! left there, and goes from the server. Once its server has its latest save, the draft goes when
//! its copy does, deleted or sent elsewhere, and gives way to it when it was written over there:
//! under another name, as most servers do, or in place ([`Wording`]).
//!
//! Mail new to Ore arrived only when a change set reads its scope on from where it had been read
//! up to the present ([`Progress::caught_up`]): a first read and a reset read what was there
//! already, and a read-back what Ore knew.

use std::collections::{HashMap, HashSet};

use jiff::Timestamp;

use crate::{
    AccountId, Applied, Category, Change, ChangeSet, Flags, Header, MailStore, Mailbox, MailboxId, MailboxRole,
    Message, MessageId, NewMessage, Placement, Progress, Reading, Refile, RemoteMailboxId, RemoteRef, Scope,
    ServerCopy, StoreError, SyncCursor, SyncScope, SyncState, Wording,
};

use super::{filing, message_id, same_message_id};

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

    /// The scopes whose servers may keep mail older than any `scope` shows of them: read at least
    /// once, and not yet back to their oldest message. Flagged has none: its mail is filed anywhere,
    /// and reading every mailbox back for the few flagged would bring in all the rest.
    pub fn older_mail(&self, scope: Scope) -> Vec<(AccountId, SyncScope)> {
        self.servers
            .every_progress()
            .filter(|(_, progress)| progress.cursor.is_some() && !progress.reached_end)
            .filter(|((account, read), _)| self.shows_read(scope, *account, read))
            .map(|(key, _)| key.clone())
            .collect()
    }

    /// Whether `scope` shows mail `account`'s server keeps under `read`.
    fn shows_read(&self, scope: Scope, account: AccountId, read: &SyncScope) -> bool {
        let filed = match read {
            SyncScope::Account => None,
            SyncScope::Mailbox(remote) => match self.mailbox_named(account, remote) {
                Some(mailbox) => Some(mailbox),
                None => return false,
            },
        };
        let kept = || filed.is_none_or(|m| !m.role.is_discarded());
        match scope {
            Scope::Flagged | Scope::Snoozed => false,
            Scope::AllInboxes | Scope::AllSent => filed.is_none_or(|m| Some(m.role) == scope.unified_role()),
            Scope::AllMail => kept(),
            Scope::Mailbox(id) => match self.mailbox(id) {
                Some(shown) if shown.account == account => match shown.role {
                    MailboxRole::Flagged => false,
                    MailboxRole::AllMail => kept(),
                    _ => filed.is_none_or(|m| m.id == id),
                },
                _ => false,
            },
        }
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
        let changed: Vec<(RemoteRef, Change)> = changes
            .changed
            .into_iter()
            .map(|(reference, change)| Ok((reference, names.changing(change)?)))
            .collect::<Result<_, StoreError>>()?;

        // Every mailbox named is known: nothing refuses from here on.
        let arrives = changes.cursor.is_some()
            && !changes.reset
            && changes.reading != Reading::Back
            && self.servers.progress(account, &changes.scope).is_some_and(|read| read.caught_up);
        if changes.reset {
            self.forget_scope(account, &changes.scope, scope_mailbox);
        }
        let mut inserted = Vec::new();
        let mut arrived = Vec::new();
        for (mailboxes, header) in upserts {
            if self.is_doomed(account, &header.reference) {
                continue;
            }
            let Some(Inserted { id, named_anew }) = self.upsert(account, header, mailboxes) else { continue };
            inserted.push(id);
            if arrives && named_anew {
                arrived.push(id);
            }
        }
        for (reference, mailboxes) in placements {
            self.restate(account, &reference, |copy| copy.mailboxes = mailboxes);
        }
        for (reference, flags) in changes.flags {
            self.restate(account, &reference, |copy| copy.flags = flags);
        }
        for (reference, change) in changed {
            self.restate(account, &reference, |copy| *copy = copy.changed_by(&change));
        }
        for (reference, category) in changes.categories {
            self.recategorize(account, &reference, category);
        }
        for reference in &changes.vanished {
            if let Some(id) = self.servers.named(account, reference) {
                self.copy_gone(account, id);
            }
            self.undoom(account, reference);
        }
        if changes.cursor.is_some() && changes.reading == (Reading::On { more: false }) {
            self.relieve_stand_ins(account, &changes.scope);
        }
        self.advance(account, changes.scope, changes.cursor, changes.reached_end, changes.reading);
        inserted.retain(|id| self.messages.contains_key(id));
        arrived.retain(|id| self.messages.contains_key(id));
        Ok(Applied { inserted, arrived })
    }

    /// Takes `header` as the message its server calls by its name, filed in `mailboxes`: in place
    /// of the message of that name here, or of the stand-in it is the server's copy of, or as the
    /// copy of a draft written here. Gives the message when it came in whole, with an id of its own.
    fn upsert(&mut self, account: AccountId, header: Header, mailboxes: Vec<MailboxId>) -> Option<Inserted> {
        let mut copy = ServerCopy {
            reference: header.reference.clone(),
            mailboxes: mailboxes.clone(),
            flags: header.flags,
            wording: None,
        };
        let mut known = self.servers.named(account, &copy.reference);
        let mut gives_way = false;
        if let Some(id) = known {
            match self.draft_as_listed(id, &header) {
                Listed::NoDraft => {}
                Listed::Same => {
                    copy.wording = self.wording_to_keep(account, id, &header);
                    self.show_server_state(account, id, copy);
                    return None;
                }
                Listed::WrittenOver => gives_way = true,
                Listed::Sent if self.is_uploading(id) => {
                    // Saved here since, the draft goes on without the copy that is mail sent now.
                    self.servers.forget_copy(account, id);
                    self.journal.messages.insert(id);
                    known = None;
                }
                Listed::Sent => gives_way = true,
            }
        } else if self.is_drafts_copy(account, &copy, &header) {
            return None;
        }
        let new = arriving(account, header, mailboxes);
        match known.and_then(|id| self.messages.get(&id)) {
            Some(message) if !gives_way && says_the_same(message, &new) => {
                let id = message.id;
                // A server may say a message anew, and sorts it again where it sorts mail itself. Its
                // size, its list and its Message-ID as written it says each time it lists it: one
                // Ore kept before it kept those learns them so.
                let said = Message {
                    message_id: message_id(new.message_id),
                    preview: new.preview,
                    size: new.size.or(message.size),
                    list_id: new.list_id.or_else(|| message.list_id.clone()),
                    category: new.category,
                    ..message.clone()
                };
                if said != *message {
                    self.put(said);
                }
                self.show_server_state(account, id, copy);
            }
            _ => {
                // The message of that name changed beyond what changes on a server, or is the
                // stand-in for this one, named or not: either gives way to the server's.
                let stale = known.or_else(|| self.stand_in_for(account, &new));
                // To the person it is the message they flagged or filed all along.
                let done = stale.and_then(|stale| self.done_here(stale));
                if let Some(stale) = stale {
                    self.remove(stale);
                }
                let id = MessageId(self.last_message + 1);
                self.insert_checked(id, new);
                self.keep_copy(account, id, copy);
                if let Some((change, since)) = done {
                    self.show_over(id, Some(change));
                    self.changed_here(id, since);
                }
                return Some(Inserted { id, named_anew: known.is_none() });
            }
        }
        None
    }

    /// What the person did to message `id` that its server hasn't answered yet, and when they last
    /// did: over the server's copy of it, or, for a stand-in, over how it was filed. None for one
    /// that stands as it was.
    fn done_here(&self, id: MessageId) -> Option<(Change, Timestamp)> {
        let message = self.messages.get(&id)?;
        let organization = self.account(message.account)?.organization;
        let before = match self.servers.copy(id) {
            Some(copy) => copy.placement(),
            None => self.stand_in_placement(message.account)?,
        };
        let since = self.servers.waiting.get(&id).copied().unwrap_or(message.received);
        Change::between(&before, &Placement::of(message), organization).map(|change| (change, since))
    }

    /// What `header`, its server's word on message `id` under the name its copy has, says of the
    /// draft written here that the message is filed as.
    fn draft_as_listed(&self, id: MessageId, header: &Header) -> Listed {
        let Some(draft) = self.drafts.get(&id) else { return Listed::NoDraft };
        let in_drafts = self.drafts_on_server(draft.account).is_some_and(|drafts| header.mailboxes.contains(&drafts));
        if !header.flags.contains(Flags::DRAFT) && !in_drafts {
            return Listed::Sent;
        }
        if self.is_uploading(id) {
            return Listed::Same;
        }
        let wording = self.servers.copy(id).and_then(|copy| copy.wording.as_ref());
        let as_before = wording.is_none_or(|wording| *wording == Wording::of(header));
        if header.draft_id.as_ref() == Some(&draft.id) && as_before { Listed::Same } else { Listed::WrittenOver }
    }

    /// What `header` says, for later listings of the draft filed as message `id` to be held to:
    /// none where a draft written over comes under another name, or while an upload is to replace
    /// what the server has.
    fn wording_to_keep(&self, account: AccountId, id: MessageId, header: &Header) -> Option<Wording> {
        let in_place = self.account(account).is_some_and(|account| account.provider.changes_drafts_in_place());
        (in_place && !self.is_uploading(id)).then(|| Wording::of(header))
    }

    /// Whether `copy`, whose name is new here and which the server lists as `header`, is a copy of a
    /// draft written here, and takes it as one: the draft's own, kept as its copy while the draft
    /// says what it says, or another in Drafts, an upload in doubt left there, which goes from the
    /// server. So does one of a draft that has left the account since: sent, it would otherwise
    /// come back as a draft to send.
    fn is_drafts_copy(&mut self, account: AccountId, copy: &ServerCopy, header: &Header) -> bool {
        let drafts = self.mailbox_with_role(account, MailboxRole::Drafts).map(|drafts| drafts.id);
        let in_drafts = drafts.is_some_and(|drafts| copy.mailboxes.binary_search(&drafts).is_ok());
        let Some(draft) = header.draft_id.as_ref().filter(|_| in_drafts) else { return false };
        let own = self.draft_message(draft).filter(|id| self.messages.get(id).is_some_and(|m| m.account == account));
        match own {
            Some(id) if self.servers.copy(id).is_none() => {
                let wording = self.wording_to_keep(account, id, header);
                self.keep_copy(account, id, ServerCopy { wording, ..copy.clone() });
                self.changed_here(id, header.received);
            }
            None if !self.servers.departed.contains(&(account, draft.clone())) => return false,
            // Due at once: it was there to delete from the moment the server had it.
            Some(_) | None => self.doom_named(account, copy.reference.clone(), header.received),
        }
        true
    }

    /// The server no longer has message `id`'s copy: the message goes, or, a draft written here
    /// whose latest save is yet to be uploaded, is uploaded anew.
    fn copy_gone(&mut self, account: AccountId, id: MessageId) {
        if self.is_uploading(id) {
            self.servers.forget_copy(account, id);
            self.journal.messages.insert(id);
        } else {
            self.remove(id);
        }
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

    /// Has the message its server calls `reference` in `category`, as the server now sorts it. A
    /// message that isn't here comes with its own.
    fn recategorize(&mut self, account: AccountId, reference: &RemoteRef, category: Category) {
        let Some(message) = self.servers.named(account, reference).and_then(|id| self.messages.get(&id)) else {
            return;
        };
        if message.category != category {
            self.put(Message { category, ..message.clone() });
        }
    }

    /// Takes `copy` as message `id`'s state on its server, and shows the message filed and
    /// flagged as the server has it, with what the server is yet to be asked made over it.
    fn show_server_state(&mut self, account: AccountId, id: MessageId, copy: ServerCopy) {
        let waiting = self.waiting_change(id);
        self.keep_copy(account, id, copy);
        self.show_over(id, waiting);
        self.end_snooze_if_back(id);
    }

    /// Keeps `copy` as message `id`'s, for whatever saves the store to write.
    pub(super) fn keep_copy(&mut self, account: AccountId, id: MessageId, copy: ServerCopy) {
        if self.servers.keep(account, id, copy) {
            self.journal.messages.insert(id);
        }
    }

    /// Forgets every message `scope` held, and how far it was read: its names went stale. The
    /// whole account's scope takes each of its mailboxes' with it. A draft written here stays,
    /// to find its copy again by the draft's id.
    fn forget_scope(&mut self, account: AccountId, scope: &SyncScope, mailbox: Option<MailboxId>) {
        let stale: Vec<MessageId> = self
            .servers
            .of(account)
            .filter(|(_, copy)| mailbox.is_none_or(|mailbox| copy.mailboxes.binary_search(&mailbox).is_ok()))
            .map(|(id, _)| id)
            .collect();
        for id in stale {
            if self.drafts.contains_key(&id) {
                self.servers.forget_copy(account, id);
                self.journal.messages.insert(id);
            } else {
                self.remove(id);
            }
        }
        let forgotten = self
            .servers
            .forget_progress(|(of, read)| *of == account && (*scope == SyncScope::Account || read == scope));
        self.journal.progress.extend(forgotten);
    }

    /// Notes how far `scope` has now been read.
    fn advance(
        &mut self,
        account: AccountId,
        scope: SyncScope,
        cursor: Option<SyncCursor>,
        reached_end: bool,
        reading: Reading,
    ) {
        let was = self.servers.progress(account, &scope).cloned().unwrap_or_default();
        let reached_end = was.reached_end || reached_end;
        let now = match cursor {
            // Read on: up to the present once the server has nothing more to say. Read back: as far
            // toward the present as before.
            Some(cursor) => {
                let caught_up = was.caught_up || reading == (Reading::On { more: false });
                Progress { cursor: Some(cursor), reached_end, caught_up }
            }
            // Where it was: a read-back, or nothing changed.
            None => Progress { reached_end, ..was.clone() },
        };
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

/// What a server's word on its copy of a message says of the draft written here that the message is
/// filed as.
enum Listed {
    /// The message is filed for no draft written here.
    NoDraft,
    /// The copy is of the draft as it is here, or of one whose latest save is yet to replace it.
    Same,
    /// The draft was written over elsewhere since its latest save was uploaded.
    WrittenOver,
    /// The draft was sent elsewhere: the copy is the message sent.
    Sent,
}

/// A message a change set brought whole, its body yet to come.
struct Inserted {
    id: MessageId,
    /// Whether its server's name for it was new here: no message of that name gave way to it.
    named_anew: bool,
}

/// An account's mailboxes by their names on its server.
pub(super) struct Names {
    account: AccountId,
    mailboxes: HashMap<RemoteMailboxId, (MailboxId, bool)>,
}

impl Names {
    pub(super) fn of(store: &MailStore, account: AccountId) -> Self {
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
    pub(super) fn filing(&self, remote: &[RemoteMailboxId]) -> Result<Vec<MailboxId>, StoreError> {
        let mut mailboxes = Vec::with_capacity(remote.len());
        for name in remote {
            let (mailbox, derived) = self.mailbox(name)?;
            if !derived {
                mailboxes.push(mailbox);
            }
        }
        Ok(filing(mailboxes))
    }

    /// `change` as it changes a message here, its mailboxes found as [`filing`](Self::filing)
    /// finds them.
    fn changing(&self, change: Change<RemoteMailboxId>) -> Result<Change, StoreError> {
        let refile = match &change.refile {
            None => None,
            Some(Refile::To(to)) => Some(Refile::To(self.filing(to)?)),
            Some(Refile::Labels { add, remove }) => {
                Some(Refile::Labels { add: self.filing(add)?, remove: self.filing(remove)? })
            }
        };
        Ok(Change { set: change.set, clear: change.clear, refile })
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
        size: header.size,
        attachments: header.attachments,
        list_id: header.list_id,
        category: header.category,
    }
}

/// Whether `message` is the message `new` describes: all it says is the same. Its filing, flags,
/// preview and size (said by one server, not another) may differ, as they change on a server while
/// the message stays itself, and a server that lists no files leaves those listed here as they are.
fn says_the_same(message: &Message, new: &NewMessage) -> bool {
    message.from == new.from
        && message.to == new.to
        && message.cc == new.cc
        && message.bcc == new.bcc
        && message.reply_to == new.reply_to
        && message.subject == new.subject
        && message.received == new.received
        && match (&message.message_id, &message_id(new.message_id.clone())) {
            (Some(id), Some(said)) => same_message_id(id, said),
            (id, said) => id == said,
        }
        && message.in_reply_to == new.in_reply_to
        && message.references == new.references
        && message.thread_hint == new.thread_hint
        && message.attachments.agrees_with(&new.attachments)
}

#[cfg(test)]
pub(super) mod tests;
