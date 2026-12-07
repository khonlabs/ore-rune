//! What is chosen in the list, and the reader following it: it leaves what it showed, and a
//! message it opens comes in from the side of the one before that the list holds it on.

use ore_core::selection::{self, Effect, Event};
use ore_core::{Action, MailIntent, MessageId, Scope};
use ore_feature_message_list as message_list;
use ore_feature_reader::Arrival;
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

    /// Opens `message` in the reader, as a click on its row does.
    pub(crate) fn open_message(&mut self, message: MessageId) {
        self.choose(Event::Choose(message));
    }

    /// Moves what is chosen on by `event`, read against the rows the list shows, and a message the
    /// reader opens is read by being opened. That reading is not a change of the person's to undo:
    /// ⌘Z still takes back what they last did.
    pub(crate) fn choose(&mut self, event: Event) {
        if let Some(opened) = self.choose_quietly(event) {
            self.mark_read(opened);
        }
    }

    /// Moves what is chosen on by `event`, as [`App::choose`] does, but leaves a message the reader
    /// opens as it was: the message it opens, if it opens one.
    pub(super) fn choose_quietly(&mut self, event: Event) -> Option<MessageId> {
        let rows = message_list::rows(self);
        let shown = self.selection.open();
        match selection::step(&mut self.selection, event, &rows) {
            Effect::None => None,
            Effect::Left => {
                self.reader.leave();
                None
            }
            Effect::Opened(message) => {
                self.reader.open(Arrival::between(shown, message, &rows));
                Some(message)
            }
        }
    }

    fn mark_read(&mut self, message: MessageId) {
        if self.store.message(message).is_some_and(|m| !m.is_read())
            && let Err(err) = self.store.apply(&MailIntent::one(Action::MarkRead(true), message), format::now())
        {
            self.report(err);
        }
    }
}

#[cfg(test)]
mod tests;
