//! Drafts written here. Each is filed as a message in its account's Drafts, so it lists, opens,
//! searches and joins its conversation as any message does, and the draft itself is kept beside
//! that message for the composer to take up again. Saving it again files it again as it now
//! stands, under the same message, and what the person did to that ([`Kept`]) stays: its flag, its
//! labels, its snooze and its muting. So does it for one that was sent, and taken back.
//!
//! A draft written elsewhere (on another device, in another app) is a message in Drafts with no
//! draft kept beside it. The composer takes one up as a draft of its own, and that draft's first
//! save files it in the message's place: the person goes on with the one message, never a copy.
//!
//! In an account that keeps its drafts on a server, each save is uploaded there in place of the
//! copy the server had ([`uploads`](super::uploads)), so a draft taken up from elsewhere replaces
//! the server's copy too. A draft that goes (discarded or sent) has its copy there let go of.

use std::sync::Arc;

use jiff::Timestamp;

use crate::{
    Account, Attachment, Attachments, Body, Draft, DraftId, DraftVersion, Flags, InlineImage, MailStore, MailboxId,
    MailboxRole, MessageId, NewMessage, Organization, OutgoingAttachment, Stamp, StoreError, filename,
};

impl MailStore {
    /// Files `draft` in its account's Drafts as it now stands, saved as `stamp` says, and gives
    /// the message it is filed as: a new one the first time, or `taken_from`, the draft written
    /// elsewhere it was taken up from, while that is still one; the same one each time after. Its
    /// text becomes the message's body, and the bytes of each file that is new since the last save
    /// pass on to whatever keeps files, as a message's do. The stamp makes the copy uploaded to the
    /// account's server, when there is one, its own.
    pub fn save_draft(
        &mut self,
        draft: Draft,
        taken_from: Option<MessageId>,
        stamp: Stamp,
    ) -> Result<MessageId, StoreError> {
        let draft = self.named_anew(draft);
        let account = self.account(draft.account).ok_or(StoreError::UnknownAccount(draft.account))?;
        let role = MailboxRole::Drafts;
        let drafts = self
            .mailbox_with_role(draft.account, role)
            .ok_or(StoreError::NoMailboxWithRole { account: account.id, role })?;
        let own = self.draft_message(&draft.id);
        let earlier = own.or(taken_from.filter(|&message| self.is_written_elsewhere(message)));
        let kept = match earlier {
            Some(earlier) => self.kept_of(earlier, account),
            None => self.sent_kept.get(&draft.id).cloned().unwrap_or_default(),
        };
        let new = NewMessage {
            account: account.id,
            mailboxes: [vec![drafts.id], kept.labels].concat(),
            preview: draft.preview(),
            received: stamp.date,
            flags: Flags::SEEN.union(Flags::DRAFT).with(Flags::FLAGGED, kept.flagged),
            attachments: attachments(&draft.files),
            ..NewMessage::from(draft.filed(account))
        };
        let (account_id, on_server) = (account.id, drafts.remote.is_some());

        let saved = earlier.and_then(|id| self.drafts.get(&id)).map(|d| d.files.clone()).unwrap_or_default();
        // Its copy on the account's server, what that one is being asked, and where uploading it stands,
        // go on as they were: this save's copy replaces that one. One of another account goes.
        let goes_on =
            on_server && earlier.and_then(|id| self.messages.get(&id)).is_some_and(|m| m.account == account.id);
        let stays = earlier.filter(|_| goes_on);
        let copy = stays.and_then(|id| self.servers.copy(id).cloned());
        let request =
            stays.and_then(|id| self.servers.requests.get(&id).filter(|asked| asked.stage.tries() > 0).cloned());
        let upload = stays.and_then(|id| self.servers.uploads.get(&id).cloned());
        let id = earlier.unwrap_or(MessageId(self.last_message + 1));
        if let Some(earlier) = earlier {
            if !goes_on {
                self.let_go_of_copy(earlier, stamp.date);
            }
            self.remove(earlier);
        }
        // Its account and its Drafts are there, checked above: nothing else refuses a message.
        self.insert(id, new)?;
        self.set_snooze(id, kept.snooze);
        self.set_muted(id, kept.muted);
        self.sent_kept.remove(&draft.id);
        if let Some(copy) = copy {
            self.keep_copy(account_id, id, copy);
        }
        if let Some(request) = request {
            self.servers.requests.insert(id, request);
        }
        if let Some(upload) = upload {
            self.servers.uploads.insert(id, upload);
        }
        for (index, file) in draft.files.iter().enumerate() {
            if saved.get(index).is_none_or(|was| !Arc::ptr_eq(&was.data, &file.data)) {
                self.journal.files.insert((id, part(index)), Arc::clone(&file.data));
            }
        }
        self.journal.bodies.insert(id, Some(Body::text(draft.plain())));
        self.text_revision += 1;
        self.drafts.insert(id, draft);
        if on_server {
            self.queue_upload(id, stamp);
        }
        Ok(id)
    }

    /// What stays of the message `earlier` as the draft it is filed for is filed again, in `account`.
    pub(super) fn kept_of(&self, earlier: MessageId, account: &Account) -> Kept {
        let Some(message) = self.messages.get(&earlier) else { return Kept::default() };
        let flagged = message.is_flagged();
        if message.account != account.id {
            return Kept { flagged, ..Kept::default() };
        }
        // Where mail lives in folders, Drafts is the one it goes to. Saved out of Trash, it is
        // thrown away no more.
        let wears = |id: &&MailboxId| self.mailbox(**id).is_some_and(|mailbox| mailbox.discarded().is_none());
        let labels = match account.organization {
            Organization::Labels => message.mailboxes.iter().filter(wears).copied().collect(),
            Organization::Folders => Vec::new(),
        };
        Kept { flagged, labels, snooze: self.snoozed_until(earlier), muted: self.mutes.contains(&earlier) }
    }

    /// Lists the files each draft came back with where some it was saved with are lost, as saving it
    /// would, and has them saved so: a draft's file is found by its place among them, and those after
    /// a lost one each moved up.
    pub(super) fn list_files_left(&mut self) {
        for (&id, draft) in &self.drafts {
            let Some(message) = self.messages.get_mut(&id) else { continue };
            if message.attachments.listed().len() == draft.files.len() {
                continue;
            }
            Arc::make_mut(message).attachments = attachments(&draft.files);
            self.journal.messages.insert(id);
            for (index, file) in draft.files.iter().enumerate() {
                self.journal.files.insert((id, part(index)), Arc::clone(&file.data));
            }
        }
    }

    /// The draft written here that `message` is filed as, for the composer to take up again.
    pub fn draft(&self, message: MessageId) -> Option<&Draft> {
        self.drafts.get(&message)
    }

    /// The picture `content_id` set in one of the drafts kept here, for words copied out of that one
    /// to bring along.
    pub fn drafted_picture(&self, content_id: &str) -> Option<&InlineImage> {
        self.drafts.values().flat_map(|draft| &draft.pictures).find(|picture| picture.content_id == content_id)
    }

    /// The message draft `id` is filed as, once it has been saved.
    pub fn draft_message(&self, id: &DraftId) -> Option<MessageId> {
        self.drafts.iter().find(|(_, draft)| draft.id == *id).map(|(message, _)| *message)
    }

    /// The copy in Sent of `draft` as it was before the person took it out of the outbox to change, where one
    /// is there: it went after all, though its server never said so ([`Draft::maybe_sent_as`]).
    pub fn sent_before(&self, draft: &Draft) -> Option<MessageId> {
        let sent_as = self.named_anew(draft.clone()).maybe_sent_as;
        let accounts = || self.accounts.iter().map(|account| account.id);
        let copies = sent_as.iter().flat_map(|id| accounts().flat_map(move |account| self.identified(account, id)));
        copies.into_iter().find(|copy| self.is_sent(copy)).map(|copy| copy.id)
    }

    /// Throws draft `id` away at `now`, sent or discarded: the message it is filed as goes for
    /// good, with its body and files, or, never saved, `taken_from`, the draft written elsewhere it
    /// was taken up from. Nothing happens for a draft never saved and taken from nothing.
    pub fn discard_draft(&mut self, id: &DraftId, taken_from: Option<MessageId>, now: Timestamp) {
        let elsewhere = taken_from.filter(|&message| self.is_written_elsewhere(message));
        if let Some(message) = self.draft_message(id).or(elsewhere) {
            self.let_go_of_copy(message, now);
            self.remove(message);
        }
    }

    /// Has `message` leave its account's server at `now`, as it leaves the account here for good: its
    /// copy there, and, of a message sent, the one Ore was yet to file in Sent.
    pub(super) fn depart(&mut self, message: MessageId, now: Timestamp) {
        self.doom(message, now);
        self.leave_unfiled(message);
    }

    /// Whether `message` is a draft, written here or elsewhere: filed in its account's Drafts, and
    /// not thrown away, as Gmail keeps the one in its Trash a draft of its kind. One is gone on
    /// with, not answered.
    pub fn is_draft(&self, message: MessageId) -> bool {
        let Some(found) = self.messages.get(&message) else { return false };
        let drafts = self.mailbox_with_role(found.account, MailboxRole::Drafts);
        drafts.is_some_and(|drafts| found.is_filed_in(drafts.id)) && !self.is_discarded(found)
    }

    /// Which version of `message`, a draft, its server has, where a draft written on elsewhere keeps its
    /// name there ([`Provider::changes_drafts_in_place`](crate::Provider::changes_drafts_in_place)): none
    /// of any other server's, whose name for it is another then.
    pub fn draft_version(&self, message: MessageId) -> Option<&DraftVersion> {
        self.servers.copy(message)?.version.as_ref()
    }

    /// Whether `message` is a draft written elsewhere: filed in its account's Drafts, with no
    /// draft of Ore's kept beside it.
    fn is_written_elsewhere(&self, message: MessageId) -> bool {
        self.is_draft(message) && !self.drafts.contains_key(&message)
    }
}

/// What the person did to a draft since they wrote it, beyond what it says: filing it again keeps it.
#[derive(Clone, Debug, Default)]
pub(super) struct Kept {
    flagged: bool,
    /// Where else than in Drafts it is filed, where mail wears labels.
    labels: Vec<MailboxId>,
    snooze: Option<Timestamp>,
    pub(super) muted: bool,
}

/// The part a draft's file at `index` is filed under: its place, counting from one.
pub(super) fn part(index: usize) -> String {
    (index + 1).to_string()
}

/// A draft's `files` as the message it is filed as lists them.
pub(super) fn attachments(files: &[OutgoingAttachment]) -> Attachments {
    let listed = files.iter().enumerate().map(|(index, file)| {
        let name = filename::sanitized(&file.name).unwrap_or_default();
        Attachment {
            part: part(index),
            sent_as: filename::sent_as(&file.name, &name),
            name,
            mime_type: file.mime_type.clone(),
            size: file.data.len() as u64,
            content_id: None,
            inline: false,
        }
    });
    listed.collect()
}

#[cfg(test)]
mod tests;
