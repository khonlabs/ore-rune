//! Mail carried out of the list and let go on a mailbox in the sidebar: what that does is the
//! store's to say ([`MailStore::file_into`](ore_core::MailStore::file_into)), and it is carried out
//! as any change to mail is ([`App::perform`]), Undo and all.

use ore_core::{Carried, MailIntent, MailboxId};
use ore_feature_message_list as message_list;

use super::App;

impl App {
    /// What letting go of `carried` on `mailbox` does. `None` where it takes none of it, or nothing
    /// would change.
    pub(crate) fn filing(&self, carried: &Carried, mailbox: MailboxId) -> Option<MailIntent> {
        let conversation = message_list::marked_together(self, carried.0.iter().copied());
        self.store.file_into(&carried.0, mailbox, self.scope, &conversation)
    }
}

#[cfg(test)]
mod tests;
