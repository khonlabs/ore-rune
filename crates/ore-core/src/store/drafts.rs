//! Drafts written here. Each is filed as a message in its account's Drafts, so it lists, opens,
//! searches and joins its conversation as any message does, and the draft itself is kept beside
//! that message for the composer to take up again. Saving it again files it again as it now
//! stands, under the same message.
//!
//! A draft written elsewhere (on another device, in another app) is a message in Drafts with no
//! draft kept beside it. The composer takes one up as a draft of its own, and that draft's first
//! save files it in the message's place: the person goes on with the one message, never a copy.
//!
//! In an account that keeps its drafts on a server, each save is uploaded there in place of the
//! copy the server had ([`uploads`](super::uploads)), so a draft taken up from elsewhere replaces
//! the server's copy too. A draft that goes (discarded or sent) goes from its server, as a message
//! deleted for good does.

use std::sync::Arc;

use jiff::Timestamp;

use crate::{
    Attachment, Attachments, Body, Category, Draft, DraftId, Flags, InlineImage, MailStore, MailboxRole, Message,
    MessageId, NewMessage, OutgoingAttachment, Stamp, StoreError, filename,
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
        let account = self.account(draft.account).ok_or(StoreError::UnknownAccount(draft.account))?;
        let role = MailboxRole::Drafts;
        let drafts = self
            .mailbox_with_role(draft.account, role)
            .ok_or(StoreError::NoMailboxWithRole { account: account.id, role })?;
        let filed = draft.filed(account);
        let new = NewMessage {
            account: account.id,
            mailboxes: vec![drafts.id],
            from: filed.from,
            to: filed.to,
            cc: filed.cc,
            bcc: filed.bcc,
            reply_to: filed.reply_to,
            subject: draft.subject.clone(),
            preview: draft.preview(),
            received: stamp.date,
            flags: Flags::SEEN.union(Flags::DRAFT),
            message_id: None,
            in_reply_to: draft.in_reply_to.clone(),
            references: draft.references.clone(),
            thread_hint: None,
            size: None,
            attachments: attachments(&draft.files),
            list_id: None,
            category: Category::Primary,
        };
        let (account_id, on_server) = (account.id, drafts.remote.is_some());

        let own = self.draft_message(&draft.id);
        let earlier = own.or(taken_from.filter(|&message| self.is_written_elsewhere(message)));
        let saved = earlier.and_then(|id| self.drafts.get(&id)).map(|d| d.files.clone()).unwrap_or_default();
        // Filed again, it stays flagged if the person flagged it.
        let flagged = earlier.and_then(|id| self.messages.get(&id)).is_some_and(Message::is_flagged);
        let flags = if flagged { new.flags.union(Flags::FLAGGED) } else { new.flags };
        // Its copy on the account's server, and where uploading it stands, go on as they were: this
        // save's copy replaces that one. One of another account goes.
        let goes_on =
            on_server && earlier.and_then(|id| self.messages.get(&id)).is_some_and(|m| m.account == account.id);
        let copy = earlier.filter(|_| goes_on).and_then(|id| self.servers.copy(id).cloned());
        let upload = earlier.filter(|_| goes_on).and_then(|id| self.servers.uploads.get(&id).cloned());
        let id = earlier.unwrap_or(MessageId(self.last_message + 1));
        if let Some(earlier) = earlier {
            if !goes_on {
                self.depart(earlier, stamp.date);
            }
            self.remove(earlier);
        }
        // Its account and its Drafts are there, checked above: nothing else refuses a message.
        self.insert(id, NewMessage { flags, ..new })?;
        if let Some(copy) = copy {
            self.servers.keep(account_id, id, copy);
        }
        if let Some(upload) = upload {
            self.servers.uploads.insert(id, upload);
        }
        for (index, file) in draft.files.iter().enumerate() {
            if saved.get(index).is_none_or(|was| !Arc::ptr_eq(&was.data, &file.data)) {
                self.journal.files.insert((id, part(index)), Arc::clone(&file.data));
            }
        }
        self.journal.bodies.insert(id, Body::text(draft.plain()));
        self.text_revision += 1;
        self.drafts.insert(id, draft);
        if on_server {
            self.queue_upload(id, stamp);
        }
        Ok(id)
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
            message.attachments = attachments(&draft.files);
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

    /// Throws draft `id` away at `now`, sent or discarded: the message it is filed as goes for
    /// good, with its body and files, or, never saved, `taken_from`, the draft written elsewhere it
    /// was taken up from. Nothing happens for a draft never saved and taken from nothing.
    pub fn discard_draft(&mut self, id: &DraftId, taken_from: Option<MessageId>, now: Timestamp) {
        let elsewhere = taken_from.filter(|&message| self.is_written_elsewhere(message));
        if let Some(message) = self.draft_message(id).or(elsewhere) {
            self.depart(message, now);
            self.remove(message);
        }
    }

    /// Has `message` leave its account's server at `now`, as it leaves the account here for good:
    /// its copy there, any that an upload in doubt left of a draft, and, of a message sent, the one
    /// Ore was yet to file in Sent.
    pub(super) fn depart(&mut self, message: MessageId, now: Timestamp) {
        self.doom(message, now);
        self.leave_unfiled(message);
        if let (Some(draft), Some(filed)) = (self.drafts.get(&message), self.messages.get(&message)) {
            self.servers.departed.insert((filed.account, draft.id.clone()));
        }
    }

    /// Whether `message` is a draft, written here or elsewhere: filed in its account's Drafts.
    /// One is gone on with, not answered.
    pub fn is_draft(&self, message: MessageId) -> bool {
        let Some(found) = self.messages.get(&message) else { return false };
        let drafts = self.mailbox_with_role(found.account, MailboxRole::Drafts);
        drafts.is_some_and(|drafts| found.is_filed_in(drafts.id))
    }

    /// Whether `message` is a draft written elsewhere: filed in its account's Drafts, with no
    /// draft of Ore's kept beside it.
    fn is_written_elsewhere(&self, message: MessageId) -> bool {
        self.is_draft(message) && !self.drafts.contains_key(&message)
    }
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
