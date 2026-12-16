//! What the person begins from home: a question for the assistant, a search, a message, a note, an
//! event, the autopilot. What it opens takes home's place in the tab, so a page that has done its
//! part leaves nothing behind.

use ore_ai::{Offer, Source, Starter};
use ore_core::{Action, MailIntent, MailboxRole, MessageId, Scope, Timestamp};
use ore_feature_assistant as assistant;
use ore_feature_autopilot as autopilot;
use ore_feature_calendar as calendar;
use ore_feature_home::Quick;
use ore_feature_message_list as message_list;
use ore_feature_workspace::{PaneId, Shows};

use super::{App, Half};

impl App {
    /// The pane of the tab that shows home, where one does.
    fn home_pane(&self) -> Option<PaneId> {
        let tab = self.workspace.tab();
        if self.selection.is_empty() { tab.pane_showing(Shows::Page) } else { None }
    }

    /// Does `begin`, and has the pane it opened stand where home did, where the person began it
    /// from there. One that opened nothing leaves home as it was.
    fn in_homes_place(&mut self, begin: impl FnOnce(&mut Self)) {
        let (tab, home) = (self.workspace.tab().id, self.home_pane());
        begin(self);
        let shown = self.workspace.tab();
        let moved_on = shown.focused().is_some_and(|used| Some(used.id) != home);
        if home.is_some() && shown.id == tab && moved_on && self.selection.is_empty() {
            self.workspace.close(Shows::Page);
        }
    }

    /// Begins `quick`, about `about`.
    pub(crate) fn begin_from_home(&mut self, quick: Quick, about: Vec<Source>) {
        let conversation = about.iter().find_map(|source| match source {
            Source::Conversation(message) => Some(*message),
            _ => None,
        });
        match (quick, conversation) {
            (Quick::Chat, _) => self.ask_from_home("", about),
            (Quick::Compose, _) => self.in_homes_place(|app| {
                app.new_message();
            }),
            (Quick::Note, _) => self.in_homes_place(Self::new_note),
            (Quick::Schedule, _) => self.in_homes_place(|app| {
                app.show_half(Half::Calendar);
                calendar::new_event(app);
            }),
            (Quick::Autopilot, _) => self.in_homes_place(|app| app.open_autopilot(about)),
            (Quick::Summarize, Some(message)) => self.ask_about_open(message, Starter::Summarize),
            (Quick::Reply, Some(message)) => self.ask_about_open(message, Starter::Reply),
            // Its times are a menu of its own, and both others are offered for a conversation alone.
            (Quick::FollowUp | Quick::Summarize | Quick::Reply, _) => {}
        }
    }

    /// Asks the assistant `question` about `about` in a chat of its own, in home's place: about
    /// the newest mail where nothing was added to it, for there to be something to answer from.
    pub(crate) fn ask_from_home(&mut self, question: &str, about: Vec<Source>) {
        if self.assistant.setup().offer() != Offer::Ready {
            return self.set_up_assistant();
        }
        let about = match about.is_empty() && !question.trim().is_empty() {
            true => Source::newest(&self.store, Scope::AllInboxes).into_iter().collect(),
            false => about,
        };
        self.in_homes_place(|app| assistant::ask_afresh(app, question, about));
    }

    /// Opens the conversation of `message` and has the assistant do `starter` with it, beside it.
    pub(crate) fn ask_about_open(&mut self, message: MessageId, starter: Starter) {
        if self.assistant.setup().offer() != Offer::Ready {
            return self.set_up_assistant();
        }
        self.go_to(message);
        if assistant::open(self) {
            assistant::start(self, starter);
        }
    }

    /// Searches all mail for `words`, the list that finds it in home's place.
    pub(crate) fn search_from_home(&mut self, words: &str) {
        self.in_homes_place(|app| {
            app.show_scope(Scope::AllMail);
            message_list::search_for(app, words);
        });
    }

    /// Opens the autopilot, on `about` where the person picked some mail for it, else on the inbox.
    pub(crate) fn open_autopilot(&mut self, about: Vec<Source>) {
        self.workspace.open(Shows::Autopilot);
        autopilot::look_at(self, about);
        autopilot::focus(self);
    }

    /// Has the conversation of `message` come back to the inbox at `until`: what of it is there
    /// leaves until then.
    pub(crate) fn follow_up_at(&mut self, message: MessageId, until: Timestamp) {
        let in_inbox = |id: &MessageId| {
            let mailboxes = self.store.message(*id).map(|message| message.mailboxes.iter());
            let mut roles = mailboxes.into_iter().flatten().filter_map(|mailbox| self.store.mailbox(*mailbox));
            roles.any(|mailbox| mailbox.role == MailboxRole::Inbox)
        };
        let conversation = self.store.conversation_at(message);
        let messages: Vec<MessageId> = match conversation.iter().any(in_inbox) {
            true => conversation.into_iter().filter(in_inbox).collect(),
            false => vec![message],
        };
        self.perform(MailIntent::new(Action::Snooze { until }, messages));
    }
}

#[cfg(test)]
mod tests;
