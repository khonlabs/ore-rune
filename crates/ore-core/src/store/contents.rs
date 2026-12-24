//! What a message says and carries, once it is read whole: its body, and its files with their bytes.
//! The store keeps neither body nor bytes: it passes them on to whatever keeps them, which they are
//! read from, and tells it what to forget. What it keeps is which files there are.

use std::sync::Arc;

use super::{MailStore, StoreError};
use crate::{Attachment, Attachments, Body, Message, MessageId};

impl MailStore {
    /// Takes `body` as `message`'s content, passing it on to whatever keeps bodies, which the
    /// reader reads it from.
    pub fn set_body(&mut self, message: MessageId, body: Body) -> Result<(), StoreError> {
        if !self.messages.contains_key(&message) {
            return Err(StoreError::UnknownMessage(message));
        }
        self.journal.bodies.insert(message, Some(body));
        self.revision += 1;
        self.text_revision += 1;
        Ok(())
    }

    /// Forgets `message`'s body and the bytes of its files, for whatever keeps them to forget too:
    /// it says something else on its server now, and is read anew once it is shown.
    pub(super) fn forget_body(&mut self, message: MessageId) {
        self.journal.bodies.insert(message, None);
        self.journal.files.retain(|(of, _), _| *of != message);
        self.revision += 1;
        self.text_revision += 1;
    }

    /// Takes `files` as `message`'s own, as it reads whole, in place of whatever was known of them
    /// from its server: they can then be kept, opened and saved.
    pub fn read_files(&mut self, message: MessageId, files: Vec<Attachment>) -> Result<(), StoreError> {
        let known = self.messages.get(&message).ok_or(StoreError::UnknownMessage(message))?;
        let read = Attachments::Read(files);
        if known.attachments != read {
            self.change(message, |message| message.attachments = read);
        }
        Ok(())
    }

    /// Whether what is known of `message`'s files falls short of what the message itself says of
    /// them, and its server has it to be read whole. What is written here says them itself.
    pub fn may_read_more(&self, message: MessageId) -> bool {
        let read = |message: &Message| matches!(message.attachments, Attachments::Read(_));
        self.messages.get(&message).is_some_and(|message| !read(message))
            && self.server_copy(message).is_some()
            && self.draft(message).is_none()
    }

    /// Takes `data` as the bytes of `message`'s file `part`, passing them on to whatever keeps
    /// files, which they are read from when the person opens or saves the file. The store keeps
    /// none itself, and shows nothing different for having them.
    pub fn set_file(&mut self, message: MessageId, part: &str, data: Arc<[u8]>) -> Result<(), StoreError> {
        self.attachment(message, part)?;
        self.journal.files.insert((message, part.to_owned()), data);
        Ok(())
    }

    /// `message`'s file or inline part `part`.
    pub fn attachment(&self, message: MessageId, part: &str) -> Result<&Attachment, StoreError> {
        let known = self.messages.get(&message).ok_or(StoreError::UnknownMessage(message))?;
        known
            .attachments
            .listed()
            .iter()
            .find(|attachment| attachment.part == part)
            .ok_or_else(|| StoreError::UnknownPart { message, part: part.to_owned() })
    }
}
