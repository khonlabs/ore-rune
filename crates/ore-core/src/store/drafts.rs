//! Drafts written here. Each is filed as a message in its account's Drafts, so it lists, opens,
//! searches and joins its conversation as any message does, and the draft itself is kept beside
//! that message for the composer to take up again. Saving it again files it again as it now
//! stands, under the same message.

use std::sync::Arc;

use jiff::Timestamp;

use crate::{
    Attachment, Body, Draft, DraftId, Flags, MailStore, MailboxRole, Message, MessageId, NewMessage,
    OutgoingAttachment, StoreError, filename,
};

impl MailStore {
    /// Files `draft` in its account's Drafts as it now stands, saved at `at`, and gives the
    /// message it is filed as: a new one the first time, the same one each time after. Its text
    /// becomes the message's body, and the bytes of each file that is new since the last save pass
    /// on to whatever keeps files, as a message's do.
    pub fn save_draft(&mut self, draft: Draft, at: Timestamp) -> Result<MessageId, StoreError> {
        let account = self.account(draft.account).ok_or(StoreError::UnknownAccount(draft.account))?;
        let role = MailboxRole::Drafts;
        let drafts = self
            .mailbox_with_role(draft.account, role)
            .ok_or(StoreError::NoMailboxWithRole { account: account.id, role })?;
        let from = account.sender(&draft.from);
        let new = NewMessage {
            account: account.id,
            mailboxes: vec![drafts.id],
            reply_to: account.reply_to(&from.email).into_iter().collect(),
            from,
            to: Draft::addresses(&draft.to),
            cc: Draft::addresses(&draft.cc),
            bcc: Draft::addresses(&draft.bcc),
            subject: draft.subject.clone(),
            preview: draft.preview(),
            received: at,
            flags: Flags::SEEN.union(Flags::DRAFT),
            message_id: None,
            in_reply_to: draft.in_reply_to.clone(),
            references: draft.references.clone(),
            thread_hint: None,
            attachments: draft.files.iter().enumerate().map(|(index, file)| attachment(index, file)).collect(),
        };

        let earlier = self.draft_message(&draft.id);
        let saved = earlier.and_then(|id| self.drafts.get(&id)).map(|d| d.files.clone()).unwrap_or_default();
        // Filed again, it stays flagged if the person flagged it.
        let flagged = earlier.and_then(|id| self.messages.get(&id)).is_some_and(Message::is_flagged);
        let flags = if flagged { new.flags.union(Flags::FLAGGED) } else { new.flags };
        let id = earlier.unwrap_or(MessageId(self.next_message + 1));
        if earlier.is_some() {
            self.remove(id);
        }
        // Its account and its Drafts are there, checked above: nothing else refuses a message.
        self.insert(id, NewMessage { flags, ..new })?;
        for (index, file) in draft.files.iter().enumerate() {
            if saved.get(index).is_none_or(|was| !Arc::ptr_eq(&was.data, &file.data)) {
                self.journal.files.insert((id, part(index)), Arc::clone(&file.data));
            }
        }
        self.journal.bodies.insert(id, Body::text(draft.text.clone()));
        self.text_revision += 1;
        self.drafts.insert(id, draft);
        Ok(id)
    }

    /// The draft written here that `message` is filed as, for the composer to take up again.
    pub fn draft(&self, message: MessageId) -> Option<&Draft> {
        self.drafts.get(&message)
    }

    /// The message draft `id` is filed as, once it has been saved.
    pub fn draft_message(&self, id: &DraftId) -> Option<MessageId> {
        self.drafts.iter().find(|(_, draft)| draft.id == *id).map(|(message, _)| *message)
    }

    /// Throws draft `id` away, sent or discarded: the message it is filed as goes for good, with
    /// its body and files. Nothing happens for a draft never saved.
    pub fn discard_draft(&mut self, id: &DraftId) {
        if let Some(message) = self.draft_message(id) {
            self.remove(message);
        }
    }
}

/// The part a draft's file at `index` is filed under: its place, counting from one.
fn part(index: usize) -> String {
    (index + 1).to_string()
}

fn attachment(index: usize, file: &OutgoingAttachment) -> Attachment {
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
}

#[cfg(test)]
mod tests;
