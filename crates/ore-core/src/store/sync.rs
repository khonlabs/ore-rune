//! What each account's server reports changed, applied. A change set is taken whole or not at
//! all: every mailbox it names is found before anything changes, so one the server hasn't listed
//! refuses the set and leaves the store as it was. What the server says stands over what the store
//! held, but for what the server is yet to be asked, which stays made over it
//! ([`request`](crate::request)): a message deleted for good here stays gone. A message known here
//! alone has no name on a server, so no change set reaches it, but for the stand-in filed for a
//! message sent: once the server's copy comes, it takes that one's place, and its body comes from
//! the server ([`standing_in`](super::standing_in)). One whose name there Ore lost is told by what it
//! says ([`sought`](super::sought)).
//!
//! A draft written here is the one to keep while its upload waits ([`uploads`](super::uploads)), and
//! its server's copy, known by the draft's id, is no more than that: it changes how the draft is
//! filed and flagged, never what it says. Listed though the answer to its upload was lost, that copy
//! is the answer. Another copy of it in Drafts is one an upload whose answer never came left there,
//! and goes from the server; where every upload was answered, it was written elsewhere, by Ore on
//! another computer or on the server's own page, and is a draft of its own ([`DraftsCopy`]). Once its
//! server has its latest save, the draft goes when its copy does, deleted, sent or written over
//! elsewhere: under another name, as most servers do, or in place ([`DraftVersion`], [`Wording`]).
//! Written over or sent in place while a save here waits, the copy is mail of its own, and that save
//! goes up beside it: neither is lost. One written elsewhere that its server changes in place stays
//! the message it is, but what was read of it is forgotten as it comes in another version, and read
//! anew.
//!
//! Mail new to Ore arrived only when a change set reads its scope on from where it had been read
//! up to the present ([`Progress::has_caught_up`]): a first read and a reset read what was there
//! already, and a read-back what Ore knew. Where the server says which messages came
//! ([`ChangeSet::came`]), the rest is old mail filed anew, and none of it arrived. One it never said
//! came, found lacking here or by a search beside sync ([`doubt`](super::doubt)) and read by its
//! name, arrived when it was received since the scope was first read up to the present
//! ([`Progress::is_new`]).

use std::collections::{HashMap, HashSet};
use std::mem;
use std::sync::Arc;

use jiff::Timestamp;

use crate::message::ids;
use crate::{
    AccountId, Applied, Behind, Category, Change, ChangeSet, Deletion, DraftVersion, Flags, Header, Likeness,
    MailStore, Mailbox, MailboxId, MailboxRole, Message, MessageId, NewMessage, Progress, Reading, Refile,
    RemoteMailboxId, RemoteRef, Scope, ServerCopy, StoreError, SyncScope, SyncState, Wording,
};

use super::sought::Found as Again;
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
        let mut mailboxes = HashMap::new();
        let filed_in = match scope {
            SyncScope::Account => {
                let read = self.servers.every_progress().filter(|((of, _), _)| *of == account);
                mailboxes.extend(read.filter_map(|((_, read), progress)| match read {
                    SyncScope::Mailbox(mailbox) => Some((mailbox.clone(), progress.clone())),
                    SyncScope::Account => None,
                }));
                None
            }
            // What an account read whole holds under a label is known by its names in the account.
            SyncScope::Mailbox(_) if self.is_label(account, scope) => None,
            SyncScope::Mailbox(remote) => match self.mailbox_named(account, remote) {
                Some(mailbox) => Some(mailbox.id),
                None => return SyncState { progress, ..SyncState::default() },
            },
        };
        let known = self.servers.known(account, filed_in);
        let (mut stand_ins, mut drafts) = (HashSet::new(), HashSet::new());
        for (id, copy) in self.servers.unsettled_of(&known) {
            if self.stands_in(id) {
                stand_ins.extend(copy.reference.clone());
            }
            if copy.flags.contains(Flags::DRAFT) {
                drafts.extend(copy.reference.clone());
            }
        }
        let sought = filed_in.map_or(0, |mailbox| self.sought_there(account, mailbox));
        SyncState { progress, known, let_go: self.let_go(account), stand_ins, drafts, sought, mailboxes }
    }

    /// The scopes whose servers may keep mail older than any `scope` shows of them, each with how far
    /// back it is here: read at least once, and not yet back to their oldest message. Flagged has none:
    /// its mail is filed anywhere, and reading every mailbox back for the few flagged would bring in all
    /// the rest.
    ///
    /// An account read whole whose server lists each label by itself
    /// ([`Provider::reads_labels_back`](crate::Provider::reads_labels_back)) is read back by the one
    /// mailbox `scope` shows of it: its Inbox may be one message in ten of what it holds.
    pub fn older_mail(&self, scope: Scope) -> Vec<Behind> {
        self.servers
            .every_progress()
            .filter(|(_, progress)| progress.cursor.is_some() && !progress.reached_end)
            .filter(|((account, read), _)| !self.is_label(*account, read) && self.shows_read(scope, *account, read))
            .filter_map(|((account, read), progress)| self.behind(scope, *account, read, progress))
            .collect()
    }

    /// What `scope` lacks of `account`'s `read`, which was read as far as `progress` says. None once the
    /// one mailbox it shows of it was read back to its oldest message by itself.
    fn behind(&self, scope: Scope, account: AccountId, read: &SyncScope, progress: &Progress) -> Option<Behind> {
        let whole = || Behind { account, scope: read.clone(), read_to: progress.read_to };
        let label = match read {
            SyncScope::Account => self.label_shown(scope, account),
            SyncScope::Mailbox(_) => None,
        };
        let Some(label) = label.map(SyncScope::Mailbox) else { return Some(whole()) };
        let apart = self.servers.progress(account, &label);
        if apart.is_some_and(|apart| apart.reached_end) {
            return None;
        }
        // Read back by whichever way went further.
        let read_to = apart.and_then(|apart| apart.read_to).into_iter().chain(progress.read_to).min();
        Some(Behind { account, scope: label, read_to })
    }

    /// The one label of `account`'s that `scope` shows, where its server lists what is under each.
    fn label_shown(&self, scope: Scope, account: AccountId) -> Option<RemoteMailboxId> {
        if !self.account(account)?.provider.reads_labels_back() {
            return None;
        }
        let shown = match scope {
            Scope::AllInboxes | Scope::AllSent => self.mailbox_with_role(account, scope.unified_role()?)?,
            Scope::Mailbox(id) => self.mailbox(id)?,
            Scope::AllMail | Scope::Flagged | Scope::Snoozed => return None,
        };
        // All Mail is no label, but every message under none of the others too.
        if shown.role == MailboxRole::AllMail { None } else { shown.remote.clone() }
    }

    /// Whether `read` is a label of an account read whole, read back by itself.
    fn is_label(&self, account: AccountId, read: &SyncScope) -> bool {
        matches!(read, SyncScope::Mailbox(_))
            && self.account(account).is_some_and(|account| account.provider.reads_labels_back())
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
        let kept = || filed.is_none_or(|m| m.discarded().is_none());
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
    pub fn apply_changes(&mut self, account: AccountId, mut changes: ChangeSet) -> Result<Applied, StoreError> {
        if self.account(account).is_none() {
            return Err(StoreError::UnknownAccount(account));
        }
        let read_to = changes.listed_to();
        // Every mailbox named is found first: nothing refuses from here on.
        let Found { scope, upserts, placements, changed } = Names::of(self, account).find(&mut changes)?;
        if changes.reset {
            self.forget_scope(account, &changes.scope, scope);
        }
        let mut applied = self.bring_in(account, &changes, upserts);
        for (reference, mailboxes) in placements {
            if !self.is_yet_to_be_filed(account, &reference, &mailboxes) {
                self.restate(account, &reference, |copy| copy.mailboxes = mailboxes.into());
            }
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
            if !self.is_yet_to_show(account, reference)
                && let Some(id) = self.servers.named(account, reference)
            {
                self.copy_gone(account, id);
            }
            self.undoom(account, reference);
        }
        if let Some(mailbox) = scope.filter(|_| changes.is_through) {
            self.end_search(account, mailbox);
        }
        self.doubt_left_out(account, &changes.scope, changes.left_out);
        if changes.cursor.is_some() && changes.reading == (Reading::On { more: false }) {
            self.relieve_stand_ins(account, &changes.scope);
        }
        let stand = Progress { cursor: changes.cursor, reached_end: changes.reached_end, read_to, new_since: None };
        self.advance(account, changes.scope, scope, stand, changes.reading);
        applied.inserted.retain(|id| self.messages.contains_key(id));
        applied.arrived.retain(|id| self.messages.contains_key(id));
        Ok(applied)
    }

    /// Takes in `upserts`, the messages `changes` brings whole, each filed as it says: which are new here,
    /// and which of `account`'s have arrived.
    fn bring_in(&mut self, account: AccountId, changes: &ChangeSet, upserts: Vec<(Vec<MailboxId>, Header)>) -> Applied {
        let arrives = changes.cursor.is_some()
            && !changes.reset
            && changes.reading != Reading::Back
            && self.servers.progress(account, &changes.scope).is_some_and(Progress::has_caught_up);
        let beside = changes.cursor.is_none() && changes.reading != Reading::Back;
        let came: Option<HashSet<&RemoteRef>> = changes.came.as_ref().map(|came| came.iter().collect());
        let times = upserts.iter().map(|(_, header)| header.received);
        let adrift = self.adrift(account, &changes.vanished, times);
        let mut applied = Applied::default();
        for (mailboxes, header) in upserts {
            if self.is_outgoing(account, &header, &mailboxes) {
                continue;
            }
            let reference = header.reference.clone();
            let has_come = match arrives {
                true => came.as_ref().is_none_or(|came| came.contains(&reference)),
                false => self.came_unsaid(account, &changes.scope, &header),
            };
            self.found_in_sent(account, &header, &mailboxes);
            self.named_by_its_server(&header);
            if self.stays_deleted(account, &header, &mailboxes) {
                continue;
            }
            let again = match self.found(account, &header, &mailboxes, &adrift) {
                Some(Again::Is(id)) => Some(id),
                Some(Again::MayBe) => continue,
                Some(Again::Deleted(key)) => {
                    self.doom_found(account, key, reference);
                    continue;
                }
                None => None,
            };
            let new = self.upsert(account, header, mailboxes, again, &adrift.vanished);
            applied.inserted.extend(new.as_ref().map(|new| new.id));
            match new {
                Some(Inserted { id, named_anew: true }) if has_come => applied.arrived.push(id),
                Some(Inserted { named_anew: true, .. }) if beside => {
                    self.servers.beside.insert((account, reference));
                }
                None if has_come && !arrives => applied.arrived.extend(self.came_beside(account, &reference)),
                _ => {}
            }
        }
        if arrives {
            for reference in changes.came.iter().flatten() {
                applied.arrived.extend(self.came_beside(account, reference));
            }
        }
        applied
    }

    /// Whether the message `header` describes, read by its name, came to `account`'s `scope` though
    /// its server never said so: one Ore lacked, or came by beside sync. One deleted for good here had
    /// come before.
    fn came_unsaid(&self, account: AccountId, scope: &SyncScope, header: &Header) -> bool {
        let key = (account, header.reference.clone());
        (self.is_lacking(account, &header.reference) || self.servers.beside.contains(&key))
            && !self.servers.doomed.contains_key(&key)
            && self.servers.progress(account, scope).is_some_and(|progress| progress.is_new(header.received))
    }

    /// The message `account`'s server calls `reference`, when Ore came by it beside sync, now that it
    /// is known to have come: once.
    fn came_beside(&mut self, account: AccountId, reference: &RemoteRef) -> Option<MessageId> {
        let was_beside = self.servers.beside.remove(&(account, reference.clone()));
        self.servers.named(account, reference).filter(|_| was_beside)
    }

    /// Takes `header` as the message its server calls by its name, filed in `mailboxes`: in place
    /// of the message of that name here, or as the one that had another until now (`again`), or in
    /// place of the stand-in it is the server's copy of, or as the copy of a draft written here.
    /// `vanished` are the messages the server says are gone along with it. Gives the message when it
    /// came in whole, with an id of its own.
    fn upsert(
        &mut self,
        account: AccountId,
        header: Header,
        mailboxes: Vec<MailboxId>,
        again: Option<MessageId>,
        vanished: &HashSet<&RemoteRef>,
    ) -> Option<Inserted> {
        let copy = ServerCopy {
            reference: Some(header.reference.clone()),
            mailboxes: mailboxes.as_slice().into(),
            flags: header.flags,
            wording: None,
            version: header.version.clone(),
        };
        let left_by = self.left_by(account, &header);
        if let Some(upload) = &left_by {
            self.upload_found(upload, &header);
        }
        let drafts_copy = match again.filter(|id| self.drafts.contains_key(id)) {
            Some(id) => DraftsCopy::Of(id),
            None => self.drafts_copy(account, &header, &mailboxes, vanished),
        };
        if let Some(upload) = left_by {
            self.upload_answered(upload);
        }
        match drafts_copy {
            DraftsCopy::Of(id) => {
                let in_place = self.changes_drafts_in_place(account);
                let wording = in_place.then(|| Wording::of(&header));
                let copy = ServerCopy { wording, version: self.version_as_uploaded(id, copy.version), ..copy };
                if self.servers.copy(id).is_none() {
                    self.keep_copy(account, id, copy);
                    self.changed_here(id, header.received);
                } else {
                    self.show_server_state(account, id, copy);
                }
                return None;
            }
            DraftsCopy::Stray => {
                // Due at once: it was there to delete from the moment the server had it.
                self.doom_named(account, header.reference, Deletion::letting_go(copy.version, header.received));
                return None;
            }
            DraftsCopy::Apart => {}
        }
        let stand_in = self.stand_in_for(account, &header, &mailboxes);
        let known = self.servers.named(account, &header.reference).or(again);
        let same = known.and_then(|id| self.messages.get(&id));
        let same = same.filter(|message| Likeness::of(message) == Likeness::of_header(&header));
        let new = arriving(account, header, mailboxes);
        // Filed as a draft written here, it is that draft's copy no more, whatever it says.
        if let Some(id) = same.map(|message| message.id).filter(|id| !self.drafts.contains_key(id)) {
            self.said_again(id, new, copy);
            return None;
        }
        // The message of that name changed beyond what changes on a server, or is the stand-in for this
        // one, named or not: either gives way to the server's.
        let inheritance = match known.or(stand_in) {
            // A draft with a save the server lacks goes on without the copy that was its own.
            Some(draft) if self.is_uploading(draft) => {
                self.servers.forget_copy(account, draft);
                self.journal.messages.insert(draft);
                None
            }
            // Listed by the server, it needs no filing there any more.
            Some(stale) => {
                self.leave_unfiled(stale);
                self.give_way(stale)
            }
            None => None,
        };
        let id = MessageId(self.last_message + 1);
        self.insert_checked(id, new);
        self.keep_copy(account, id, copy);
        if let Some(inheritance) = inheritance {
            self.inherit(id, inheritance);
        }
        Some(Inserted { id, named_anew: known.is_none() })
    }

    /// Takes message `id` as its server says it anew: `new`, which says the same, and `copy`, its copy
    /// there. A server sorts mail again where it sorts mail itself. The size, the list and the
    /// Message-ID as written it says each time it lists the message: one Ore kept before it kept those
    /// learns them so. What files the message has is Ore's reading of what the server says, which a later
    /// Ore reads better, but of a draft in another version, whose files may be others now.
    fn said_again(&mut self, id: MessageId, new: NewMessage, copy: ServerCopy) {
        let Some(message) = self.messages.get(&id) else { return };
        let before = self.servers.copy(id).and_then(|before| before.version.clone());
        let changed = match (&before, &copy.version) {
            (Some(before), Some(now)) => !before.is_marked_as(now),
            (before, now) => before.is_some() != now.is_some(),
        };
        let said = Message {
            message_id: message_id(new.message_id),
            preview: new.preview,
            // A server may keep what it sent as it was delivered, with no word of whom it went to unseen.
            bcc: if new.bcc.is_empty() { message.bcc.clone() } else { new.bcc },
            size: new.size.or(message.size),
            list_id: new.list_id.or_else(|| message.list_id.clone()),
            category: new.category,
            attachments: if changed { new.attachments } else { message.attachments.told(new.attachments) },
            ..Message::clone(message)
        };
        let account = message.account;
        self.text_revision += u64::from(said.preview != message.preview);
        if said != **message {
            self.change(id, |message| *message = said);
        }
        if changed {
            self.forget_body(id);
        }
        // Listed again as it was, it says what it was read whole to say.
        let version = if changed { copy.version } else { before.or(copy.version) };
        self.show_server_state(account, id, ServerCopy { version, ..copy });
    }

    /// The version to hold the copy of the draft filed as message `id` to, listed in version `listed`:
    /// the one before, where that alone was read whole. Letting go of the copy, its server is then asked
    /// whether it says still what Ore uploaded, whatever its listings leave out.
    fn version_as_uploaded(&self, id: MessageId, listed: Option<DraftVersion>) -> Option<DraftVersion> {
        let tells = |version: &DraftVersion| version.says().is_some();
        let before = self.servers.copy(id).and_then(|copy| copy.version.clone()).filter(tells);
        listed.clone().filter(tells).or(before).or(listed)
    }

    /// Whether `header` says of the draft filed as message `id` what the server said of its copy
    /// before, on a server that changes drafts in place: one written over elsewhere says otherwise.
    /// Where its versions don't tell, as neither of a draft in a list was read whole, what is listed of
    /// it does; and where nothing is known of what it said, whether it was changed at all since.
    fn says_as_before(&self, id: MessageId, header: &Header) -> bool {
        let Some(before) = self.servers.copy(id) else { return true };
        let by_version =
            before.version.as_ref().zip(header.version.as_ref()).and_then(|(one, other)| one.says_as(other));
        by_version.unwrap_or_else(|| match &before.wording {
            Some(wording) => *wording == Wording::of(header),
            None => !header.revised,
        })
    }

    /// What the message `header` describes, filed in `mailboxes`, is to the drafts written here, by
    /// its name and by what its copies carry ([`strays`](super::strays)). `vanished` are the messages the server says
    /// are gone along with it.
    fn drafts_copy(
        &self,
        account: AccountId,
        header: &Header,
        mailboxes: &[MailboxId],
        vanished: &HashSet<&RemoteRef>,
    ) -> DraftsCopy {
        if let Some(id) = self.servers.named(account, &header.reference) {
            let Some(own) = self.drafts.get(&id) else { return DraftsCopy::Apart };
            // Sent on the server's own page, it may keep its name and is a draft no more.
            let is_draft = self.is_draft_there(account, header, mailboxes);
            // Written over in place, it is no copy of what was written here, saved again since or not.
            let is_its_own = match self.changes_drafts_in_place(account) {
                true => self.says_as_before(id, header),
                false => self.is_uploading(id) || header.draft_id.as_ref() == Some(&own.id),
            };
            return if is_draft && is_its_own { DraftsCopy::Of(id) } else { DraftsCopy::Apart };
        }
        let drafts = self.mailbox_with_role(account, MailboxRole::Drafts).map(|drafts| drafts.id);
        let in_drafts = drafts.is_some_and(|drafts| mailboxes.contains(&drafts));
        let strayed = self.strayed(account, header);
        let in_doubt = strayed.is_some();
        let Some(draft) = strayed.or(header.draft_id.as_ref()).filter(|_| in_drafts) else { return DraftsCopy::Apart };
        let stray = if in_doubt { DraftsCopy::Stray } else { DraftsCopy::Apart };
        let own = self.draft_message(draft).filter(|id| self.messages.get(id).is_some_and(|m| m.account == account));
        let Some(id) = own else { return stray };
        let copy = self.servers.copy(id);
        // One that may have been moved goes on where it went.
        let is_gone = |name: &RemoteRef| vanished.contains(name) && !self.may_have_moved(account, id);
        if copy.is_some_and(|copy| !copy.reference.as_ref().is_some_and(is_gone)) {
            return stray;
        }
        match self.servers.uploads.get(&id) {
            // An upload yet to be answered, or that never was, got there.
            Some(_) if in_doubt => DraftsCopy::Of(id),
            // Saved here since, it is uploaded beside the one written elsewhere: neither is lost.
            Some(_) => DraftsCopy::Apart,
            None if copy.is_some() && self.is_earlier_save(account, id, header) => DraftsCopy::Stray,
            // Written over elsewhere, it goes with the copy that was its own.
            None if copy.is_some() => DraftsCopy::Apart,
            // Its copy's name went stale, and this is its new one.
            None => DraftsCopy::Of(id),
        }
    }

    /// The server no longer has message `id`'s copy where it was: the message goes, or, a draft written
    /// here whose latest save is yet to be uploaded, is uploaded anew. One that may have been moved, by a
    /// try whose answer never came, is taken for moved, and sought where it went.
    pub(super) fn copy_gone(&mut self, account: AccountId, id: MessageId) {
        if self.is_uploading(id) {
            self.servers.forget_copy(account, id);
            self.journal.messages.insert(id);
        } else if self.may_have_moved(account, id) {
            self.made(account, id, None);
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
        self.show_server_state(account, id, copy);
    }

    /// Has the message its server calls `reference` in `category`, as the server now sorts it. A
    /// message that isn't here comes with its own.
    fn recategorize(&mut self, account: AccountId, reference: &RemoteRef, category: Category) {
        let Some(message) = self.servers.named(account, reference).and_then(|id| self.messages.get(&id)) else {
            return;
        };
        if message.category != category {
            let id = message.id;
            self.change(id, |message| message.category = category);
        }
    }

    /// Takes `copy` as message `id`'s state on its server, and shows the message filed and
    /// flagged as the server has it, with what the server is yet to be asked made over it. The flags
    /// it had that the server doesn't say of a message it keeps ([`Provider::flags_unsaid`]).
    fn show_server_state(&mut self, account: AccountId, id: MessageId, mut copy: ServerCopy) {
        let unsaid = self.account(account).map_or(Flags::empty(), |account| account.provider.flags_unsaid());
        let had = self.servers.copy(id).map(ServerCopy::placement);
        copy.flags = copy.flags.union(had.as_ref().map_or(Flags::empty(), |had| had.flags.intersection(unsaid)));
        let waiting = self.waiting_over(id, &copy);
        self.keep_copy(account, id, copy);
        self.show_over(id, waiting);
        self.end_snooze_if_filed(id);
        if let Some(had) = had {
            self.end_snooze_if_refiled(id, &had.mailboxes);
        }
    }

    /// Keeps `copy` as message `id`'s, for whatever saves the store to write.
    pub(super) fn keep_copy(&mut self, account: AccountId, id: MessageId, mut copy: ServerCopy) {
        copy.mailboxes = self.alike.filing(&copy.mailboxes);
        let described = self.messages.get(&id).is_some_and(|message| message.size.is_some());
        if self.servers.keep(account, id, copy, described) {
            self.journal.messages.insert(id);
        }
    }

    /// Forgets how far `scope` was read, and what the server calls each message it held: its names
    /// went stale. Reading it anew finds what is there still. The whole account's scope takes each of its
    /// mailboxes' with it, and every message. A draft written here stays, to find its copy again by
    /// the draft's id.
    fn forget_scope(&mut self, account: AccountId, scope: &SyncScope, mailbox: Option<MailboxId>) {
        let stale: Vec<MessageId> = self.servers.known(account, mailbox).messages().collect();
        for id in stale {
            if self.drafts.contains_key(&id) {
                self.servers.forget_copy(account, id);
                self.journal.messages.insert(id);
            } else if mailbox.is_some() {
                self.lose_name(account, id);
            } else {
                self.remove(id);
            }
        }
        let forgotten = self
            .servers
            .forget_progress(|(of, read)| *of == account && (*scope == SyncScope::Account || read == scope));
        self.journal.progress.extend(forgotten);
    }

    /// Notes how far `scope`, `mailbox` where it is one, has now been read: a change set read it as
    /// `reading` says, up to `stand`'s cursor and back to its `read_to`.
    fn advance(
        &mut self,
        account: AccountId,
        scope: SyncScope,
        mailbox: Option<MailboxId>,
        stand: Progress,
        reading: Reading,
    ) {
        let was = self.servers.progress(account, &scope).cloned().unwrap_or_default();
        let reached_end = was.reached_end || stand.reached_end;
        // Once read up to the present, reading on lists what came since, and says nothing of old mail.
        let lists_back = reading == Reading::Back || !was.has_caught_up();
        let read_to = was.read_to.into_iter().chain(stand.read_to.filter(|_| lists_back)).min();
        let now = match stand.cursor {
            // Read on: up to the present once the server has nothing more to say. Read back: as far
            // toward the present as before.
            Some(cursor) => {
                let has_caught_up = reading == (Reading::On { more: false });
                let new_since = was.new_since.or_else(|| has_caught_up.then(|| self.newest_in(account, mailbox)));
                Progress { cursor: Some(cursor), reached_end, read_to, new_since }
            }
            // Where it was: a read-back, or nothing changed.
            None => Progress { reached_end, ..was.clone() },
        };
        if now != was {
            self.servers.set_progress(account, scope.clone(), now);
            self.journal.progress.insert((account, scope));
        }
    }

    /// When the newest mail others sent `account` came, of what its server files in `mailbox` (all
    /// it has for none): before any could where there is none. What the person sent says nothing of
    /// when mail came, and may be dated ahead, scheduled on the server
    /// ([`scheduled_for`](Self::scheduled_for)).
    fn newest_in(&self, account: AccountId, mailbox: Option<MailboxId>) -> Timestamp {
        let from_others = |message: &&Message| self.account(account).is_none_or(|own| !own.owns(&message.from.email));
        let known = self.servers.known(account, mailbox);
        let messages = known.messages().filter_map(|id| self.message(id));
        messages.filter(from_others).map(|message| message.received).max().unwrap_or(Timestamp::UNIX_EPOCH)
    }

    /// Takes back message `id`'s copy on its server as it was saved.
    pub(super) fn restore_copy(&mut self, id: MessageId, copy: ServerCopy) -> Result<(), StoreError> {
        let message = self.messages.get(&id).ok_or(StoreError::UnknownMessage(id))?;
        let (account, described) = (message.account, message.size.is_some());
        self.check_filing(account, &copy.mailboxes)?;
        if let Some(reference) = &copy.reference
            && self.servers.named(account, reference).is_some_and(|other| other != id)
        {
            return Err(StoreError::DuplicateRemoteRef { account, reference: reference.clone() });
        }
        let mailboxes = self.alike.filing(&filing(copy.mailboxes.to_vec()));
        self.servers.keep(account, id, ServerCopy { mailboxes, ..copy }, described);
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

/// What a message a server lists is to the drafts written here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DraftsCopy {
    /// The copy of the draft filed as this message.
    Of(MessageId),
    /// One an upload whose answer never came left there, which goes from the server.
    Stray,
    /// None of theirs: a message of its own, a draft written elsewhere among them.
    Apart,
}

/// A message a change set brought whole, its body yet to come.
struct Inserted {
    id: MessageId,
    /// Whether its server's name for it was new here: no message of that name gave way to it.
    named_anew: bool,
}

/// What a change set files, where it says to by the mailboxes' names on the server, found here.
struct Found {
    /// The mailbox its scope is, where it is one.
    scope: Option<MailboxId>,
    upserts: Vec<(Vec<MailboxId>, Header)>,
    placements: Vec<(RemoteRef, Vec<MailboxId>)>,
    changed: Vec<(RemoteRef, Change)>,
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

    /// Takes out of `changes` what it files, each mailbox it names found.
    fn find(&self, changes: &mut ChangeSet) -> Result<Found, StoreError> {
        let scope = match &changes.scope {
            SyncScope::Account => None,
            SyncScope::Mailbox(remote) => Some(self.mailbox(remote)?.0),
        };
        let upserts = mem::take(&mut changes.upserts).into_iter();
        let placements = mem::take(&mut changes.placements).into_iter();
        let changed = mem::take(&mut changes.changed).into_iter();
        Ok(Found {
            scope,
            upserts: upserts.map(|header| Ok((self.filing(&header.mailboxes)?, header))).collect::<Result<_, _>>()?,
            placements: placements
                .map(|(reference, mailboxes)| Ok((reference, self.filing(&mailboxes)?)))
                .collect::<Result<_, _>>()?,
            changed: changed
                .map(|(reference, change)| Ok((reference, self.changing(change)?)))
                .collect::<Result<_, _>>()?,
        })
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
        from: header.from.into(),
        to: header.to.into(),
        cc: header.cc.into(),
        bcc: header.bcc.into(),
        reply_to: header.reply_to.into(),
        subject: header.subject,
        preview: header.preview,
        received: header.received,
        flags: header.flags,
        message_id: message_id(header.message_id.map(Arc::from)),
        in_reply_to: message_id(header.in_reply_to.map(Arc::from)),
        references: ids(&header.references),
        thread_hint: header.thread_hint.map(Arc::from),
        size: header.size,
        attachments: header.attachments,
        list_id: header.list_id.map(Arc::from),
        category: header.category,
    }
}

#[cfg(test)]
pub(super) mod tests;
