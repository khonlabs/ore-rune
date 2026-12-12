//! Gmail's importance markers: a message is important while it wears its account's Important
//! label. Marking one is an [`Action::MarkImportant`] like a flag, which ⌘Z takes back and the
//! server hears of as the label on or off. Mail of an account without that label (IMAP folders)
//! has no marker.
//!
//! [`Action::MarkImportant`]: crate::Action::MarkImportant

use crate::{MailStore, MailboxRole, Message};

impl MailStore {
    /// Whether `message` is marked important; `None` when its account marks no importance.
    pub fn importance(&self, message: &Message) -> Option<bool> {
        let important = self.mailbox_with_role(message.account, MailboxRole::Important)?;
        Some(message.is_filed_in(important.id))
    }
}

#[cfg(test)]
mod tests;
