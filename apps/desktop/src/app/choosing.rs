//! What is chosen in the list, and the reader following it: it leaves what it showed, and a
//! message it opens comes in from the side of the one before that the list holds it on.

use ore_core::selection::{self, Effect, Event};
use ore_core::{Action, MailIntent, MailboxId, MailboxRole, MessageId, Scope};
use ore_feature_message_list as message_list;
use ore_feature_reader::Arrival;
use ore_feature_workspace::Shows;
use ore_ui::format;

use super::App;

impl App {
    /// Shows `scope`, ending any search: choosing a scope is going to it.
    pub(crate) fn open_scope(&mut self, scope: Scope) {
        message_list::end_search(self);
        if self.scope != scope {
            self.scope = scope;
            self.forget_failed_older();
            self.choose(Event::Clear);
        }
    }

    /// Shows `scope` in the list, beside what the tab shows: the person chose it.
    pub(crate) fn show_scope(&mut self, scope: Scope) {
        self.workspace.open(Shows::List);
        self.open_scope(scope);
    }

    /// Opens `message` in the reader, as a click on its row does.
    pub(crate) fn open_message(&mut self, message: MessageId) {
        self.choose(Event::Choose(message));
    }

    /// Opens `message` in the reader wherever it is: one of the conversation open is opened up
    /// in it, the list left as it is, and any other where the list shows it
    /// ([`App::scope_showing`]), under its tab when the inbox open shows tabs. Nothing once it is
    /// gone.
    pub(crate) fn go_to(&mut self, message: MessageId) {
        let Some(scope) = self.scope_showing(message) else { return };
        let beside = self.selection.open().is_some_and(|open| self.store.is_in_conversation(message, open));
        if !beside {
            self.open_scope(scope);
        }
        message_list::reveal(self, message);
        self.open_message(message);
    }

    /// The scope to open `message` in: the one open when that lists it, as a row or a message of a
    /// conversation's, else every Inbox while it waits in one, else a mailbox it is filed in. None
    /// once it is gone.
    pub(crate) fn scope_showing(&self, message: MessageId) -> Option<Scope> {
        let filed = &self.store.message(message)?.mailboxes;
        if message_list::lists(self, message) {
            return Some(self.scope);
        }
        let role = |mailbox: &MailboxId| self.store.mailbox(*mailbox).map(|mailbox| mailbox.role);
        if filed.iter().any(|mailbox| role(mailbox) == Some(MailboxRole::Inbox)) {
            return Some(Scope::AllInboxes);
        }
        Some(filed.first().map_or(Scope::AllMail, |mailbox| Scope::Mailbox(*mailbox)))
    }

    /// Moves what is chosen on by `event`, read against the rows the list shows, and a message the
    /// reader opens, in the page of the tab that shows, is read by being opened. That reading is
    /// not a change of the person's to undo: ⌘Z still takes back what they last did.
    pub(crate) fn choose(&mut self, event: Event) {
        if let Some(opened) = self.choose_quietly(event) {
            self.mark_read(opened);
        }
    }

    /// Moves what is chosen on by `event`, as [`App::choose`] does, but leaves a message the reader
    /// opens as it was: the message it opens, if it opens one. The one open chosen again comes back
    /// into sight, its page put away or not.
    pub(super) fn choose_quietly(&mut self, event: Event) -> Option<MessageId> {
        let rows = message_list::chosen_rows(self);
        let shown = self.selection.open();
        let again = matches!(event, Event::Choose(message) if shown == Some(message));
        match selection::step(&mut self.selection, event, &rows) {
            Effect::None => {
                if again {
                    self.workspace.open(Shows::Page);
                }
                None
            }
            Effect::Left => {
                self.reader.leave();
                None
            }
            Effect::Opened(message) => {
                self.reader.open(Arrival::between(shown, message, &rows));
                self.workspace.open(Shows::Page);
                Some(message)
            }
        }
    }

    /// Reads what opening `row` shows, as a mark on it goes ([`message_list::marked_together`]): its
    /// message, every copy of it, or, while the list is by conversation, every unread message of the
    /// conversation where it lies, as the reader shows it whole.
    fn mark_read(&mut self, row: MessageId) {
        let read_together = message_list::marked_together(self, [row]);
        self.read(read_together);
    }

    /// Reads those of `found`, mail its server had of a conversation Ore held in part, that are of
    /// the one open, which its opening read as far as Ore held it. Whether there were any.
    pub(super) fn read_rest_of(&mut self, found: &[MessageId]) -> bool {
        let is_read = |app: &Self, id| app.store.message(id).is_some_and(ore_core::Message::is_read);
        let Some(open) = self.selection.open().filter(|&open| !found.is_empty() && is_read(self, open)) else {
            return false;
        };
        let read_together = message_list::marked_together(self, [open]);
        self.read(read_together.into_iter().filter(|id| found.contains(id)))
    }

    /// Marks those of `messages` that are unread read. Whether there were any.
    fn read(&mut self, messages: impl IntoIterator<Item = MessageId>) -> bool {
        let is_unread = |id: &MessageId| self.store.message(*id).is_some_and(|m| !m.is_read());
        let unread: Vec<MessageId> = messages.into_iter().filter(is_unread).collect();
        let any = !unread.is_empty();
        if any && let Err(err) = self.store.apply(&MailIntent::new(Action::MarkRead(true), unread), format::now()) {
            self.report(err);
        }
        any
    }
}

#[cfg(test)]
mod tests;
