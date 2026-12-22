//! What the person does to the list's rows, wherever they do it: a row's own buttons, the toolbar,
//! the keys and menus, a drag onto a mailbox in the sidebar, a notification's buttons. A row may
//! stand for a conversation, so each goes as far into it as Gmail's do
//! ([`MailStore::reach`](ore_core::MailStore::reach)), what its server has of it that Ore lacks
//! included ([`threads`](super::sync)). It is carried out as any change to mail is
//! ([`App::change_mail`]), Undo and all.

use ore_core::{Action, Carried, MailIntent, MailboxId, MessageId};
use ore_feature_message_list as message_list;
use ore_ui::format;

use super::App;

impl App {
    /// Carries out `intent` on the rows its messages stand for: on them, and as far into the
    /// conversation each lies in as what it does goes. A message the list doesn't show, as a
    /// notification names one, stands for its conversation the same.
    pub(crate) fn perform_on_rows(&mut self, intent: MailIntent) {
        let MailIntent { action, messages } = intent;
        let now = format::now();
        let whole = self.acted_on_whole(&action, &messages);
        let reached = message_list::reach(self, &action, &messages);
        if let Some(change) = self.change_mail(MailIntent::new(action.clone(), reached)) {
            self.threads_changed(&action, &whole, now, change);
        }
    }

    /// Those of `messages` whose conversations `action` is done to whole: none while each row is a
    /// message. What lies in Trash or Junk lies apart from the rest of its conversation, and what is
    /// done to it there is done to it alone, but for bringing it back.
    fn acted_on_whole(&self, action: &Action, messages: &[MessageId]) -> Vec<MessageId> {
        if !self.choices.group_conversations {
            return Vec::new();
        }
        let is_kept = |id: &MessageId| self.store.message(*id).is_some_and(|message| !self.store.is_discarded(message));
        let comes_back = *action == Action::MoveToInbox;
        messages.iter().copied().filter(|id| comes_back || is_kept(id)).collect()
    }

    /// What letting go of `carried`, mail carried out of the list, on `mailbox` in the sidebar does
    /// ([`MailStore::file_into`](ore_core::MailStore::file_into)). `None` where it takes none of it,
    /// or nothing would change.
    pub(crate) fn filing(&self, carried: &Carried, mailbox: MailboxId) -> Option<MailIntent> {
        let conversations = message_list::whole_rows(self, carried.0.iter().copied());
        self.store.file_into(&carried.0, mailbox, self.scope, &conversations, format::now())
    }
}

#[cfg(test)]
mod tests;
