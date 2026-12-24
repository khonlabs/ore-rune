//! What is chosen in the list, and the reader following it: it leaves what it showed, and a
//! message it opens comes in from the side of the one before that the list holds it on. Opening a
//! conversation reads it, and what comes into the one open is read as the person sees it
//! ([`App::follow_conversation`]).

use ore_core::open_conversation::{self, Held};
use ore_core::selection::{self, Cause, Effect, Event, Rows, Stood};
use ore_core::{Action, MailIntent, MailboxId, MailboxRole, MessageId, Scope, Timestamp};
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
    /// into sight, its page put away or not, and is opened anew: what of its conversation was marked
    /// unread meanwhile is new to the person again.
    pub(super) fn choose_quietly(&mut self, event: Event) -> Option<MessageId> {
        let rows = match event {
            // What a change taken back brings back goes by its own name, not by what was chosen of its
            // conversation meanwhile.
            Event::These(_) => Rows::from(message_list::rows(self).to_vec()),
            _ => message_list::chosen_rows(self),
        };
        let shown = self.selection.open();
        let again = matches!(event, Event::Choose(message) if shown == Some(message));
        let follows = matches!(event, Event::Changed { .. });
        let opened = match selection::step(&mut self.selection, event, &rows) {
            Effect::None => shown.filter(|_| again)?,
            Effect::Left => {
                self.reader.leave();
                self.workspace.follow(&self.selection);
                return None;
            }
            Effect::Opened(message) => {
                // Its row slides into the place of the one filed away, and it is there at once.
                let arrival = if follows { Arrival::InPlace } else { Arrival::between(shown, message, &rows) };
                self.reader.open(arrival);
                message
            }
        };
        self.workspace.open(Shows::Page);
        let held = Held::with(&self.store, opened);
        self.tell_reader(opened, open_conversation::Event::Opened(held));
        Some(opened)
    }

    /// Follows what the open conversation holds now. What came into it since the person last had it
    /// before them is read once they do, as what they open is, and no sooner: until then it waits,
    /// unread, on every device. True when it read any.
    pub(super) fn follow_conversation(&mut self) -> bool {
        let Some(open) = self.selection.open() else { return false };
        let (held, seen) = (Held::with(&self.store, open), self.sees_page());
        self.tell_reader(open, open_conversation::Event::Holds { held, seen })
    }

    /// Has the reader follow what `event` did to the conversation of `open`, the message open, and
    /// reads what the person sees of it for the first time, as far as opening `open` would. True
    /// when it read any.
    fn tell_reader(&mut self, open: MessageId, event: open_conversation::Event) -> bool {
        let open_conversation::Effect::Read(mut seen) = self.reader.follow(event) else { return false };
        let opened = message_list::marked_together(self, [open]);
        seen.retain(|message| opened.contains(message));
        let reads = !seen.is_empty();
        if reads {
            self.read(seen, format::now());
        }
        reads
    }

    /// Where what is chosen stands in the list, before a change to mail that it is to follow
    /// ([`App::follow_change`]).
    pub(crate) fn stood(&self) -> Stood {
        self.selection.stood(&message_list::chosen_rows(self))
    }

    /// Moves what is chosen on once the mail changed by `cause`, having `stood` as it did before:
    /// where the open message left the list and the rest of its conversation didn't, to that.
    pub(crate) fn follow_change(&mut self, stood: Stood, cause: Cause) {
        let rest = self.selection.open().and_then(|open| message_list::row_of(self, open));
        self.choose(Event::Changed { stood: Stood { next: rest.or(stood.next), ..stood }, cause });
    }

    /// Whose doing `action` on `messages` is to what is open, the person having asked for it in the
    /// window: before it is done.
    pub(super) fn cause_of(&self, action: &Action, messages: &[MessageId]) -> Cause {
        let Some(open) = self.selection.open() else { return Cause::Marked };
        let files = action.is_triage() || *action == Action::DeleteForever;
        if files && messages.contains(&open) {
            Cause::Filed
        } else if messages.iter().any(|&message| self.store.is_in_conversation(message, open)) {
            Cause::Marked
        } else {
            Cause::Elsewhere
        }
    }

    /// Has what is chosen, what the reader knows of the conversation open, in this tab and the
    /// others, the answers being written and the files on their way follow each message that gave way
    /// to another, as one just sent does to its server's copy: it is the same message to the person,
    /// so the reader goes on showing it in place, as they left it.
    pub(super) fn follow_successors(&mut self) {
        let now = |message| self.store.goes_on_as(message);
        self.selection = self.selection.renamed(now);
        self.reader.rename(now);
        self.workspace.rename_left(now);
        self.dock.rename(now);
        self.originals.rename(now);
        self.bodies.follow_successors(now);
        self.files.rename(now);
        self.sources.rename(now);
    }

    /// Reads what opening `row` shows, as a mark on it goes ([`message_list::marked_together`]): its
    /// message, every copy of it, or, while the list is by conversation, every unread message of the
    /// conversation where it lies, as the reader shows it whole, with what its server has of it that
    /// Ore lacks once that comes.
    fn mark_read(&mut self, row: MessageId) {
        let now = format::now();
        self.read(message_list::marked_together(self, [row]), now);
        // What lies in Trash or Junk is read as far as it lies there, and no server is asked for that.
        if self.choices.group_conversations && !self.store.message(row).is_some_and(|m| self.store.is_discarded(m)) {
            self.thread_read(row, now);
        }
    }

    /// Marks `messages` read at `now`, the person having them before them.
    fn read(&mut self, messages: Vec<MessageId>, now: Timestamp) {
        if let Err(err) = self.store.apply(&MailIntent::new(Action::MarkRead(true), messages), now) {
            self.report(err);
        }
    }
}

#[cfg(test)]
mod tests;
