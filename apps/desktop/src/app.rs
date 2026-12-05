use ore_core::{Action, MailIntent, MailStore, MessageId, Scope, StoreError, Undo, fixture};
use ore_feature_message_list::{self as message_list, MessageList};
use ore_feature_reader::Reader;
use ore_ui::Theme;
use rune_kit::shell::PaneState;

/// The window's state. Features reach it only through their host traits (`hosts.rs`).
pub struct App {
    pub(crate) theme: Theme,
    pub(crate) store: MailStore,
    pub(crate) selection: Selection,
    pub(crate) message_list: MessageList,
    pub(crate) reader: Reader,
    /// What takes back the last change the person made, until they make another.
    pub(crate) undo: Option<Undo>,
    /// The last thing that went wrong, shown until the person dismisses it.
    pub(crate) notice: Option<String>,
    pub(crate) sidebar: PaneState,
    /// The message list's share of the space beside the sidebar; the reader takes the rest.
    pub(crate) list_ratio: f32,
}

/// What is open: a scope in the sidebar, and maybe one of its messages in the reader.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Selection {
    pub(crate) scope: Scope,
    pub(crate) message: Option<MessageId>,
}

/// A named state for headless snapshots: its name, and how it changes the launch state.
pub(crate) type Scene = (&'static str, fn(&mut App));

/// `--snap out.png --scene reading` renders the window in that state.
pub(crate) const SCENES: &[Scene] = &[
    ("reading", |s: &mut App| {
        if let Some(first) = message_list::rows(s).first().copied() {
            s.open_message(first);
        }
    }),
    ("empty", |s: &mut App| s.open_scope(Scope::Mailbox(fixture::WORK_TRASH))),
];

impl App {
    /// Until accounts exist, Ore opens on the demo accounts with All Inboxes open.
    pub fn new() -> Self {
        Self {
            theme: Theme::ore(),
            store: fixture::demo(),
            selection: Selection { scope: Scope::AllInboxes, message: None },
            message_list: MessageList::default(),
            reader: Reader::default(),
            undo: None,
            notice: None,
            sidebar: PaneState::new(240.0).range(184.0, 360.0),
            list_ratio: 0.4,
        }
    }

    pub(crate) fn open_scope(&mut self, scope: Scope) {
        if self.selection.scope != scope {
            self.selection = Selection { scope, message: None };
        }
    }

    /// Opens `message` in the reader and marks it read, as reading it does. Being read by being
    /// opened is not a change of the person's to undo: ⌘Z still takes back what they last did.
    pub(crate) fn open_message(&mut self, message: MessageId) {
        let Some(m) = self.store.message(message) else {
            return self.report(StoreError::UnknownMessage(message));
        };
        let unread = !m.is_read();
        self.selection.message = Some(message);
        if unread && let Err(err) = self.store.apply(&MailIntent::one(Action::MarkRead(true), message)) {
            self.report(err);
        }
    }

    /// Carries out `intent`, keeping what undoes it. When it takes the open message out of the
    /// open list (archiving it), the message that slides into its row opens next, as in every
    /// mail app.
    pub(crate) fn perform(&mut self, intent: MailIntent) {
        let neighbour = self.selection.message.and_then(|m| message_list::neighbour(self, m));
        match self.store.apply(&intent) {
            Ok(undo) if !undo.is_empty() => self.undo = Some(undo),
            Ok(_) => {}
            Err(err) => return self.report(err),
        }
        self.follow_list(neighbour);
    }

    /// Takes back the last change, if there is one to take back.
    pub(crate) fn undo(&mut self) -> bool {
        let Some(undo) = self.undo.take() else { return false };
        self.store.undo(&undo);
        // The message the change took away is back: it opens again where it was.
        if let Some(message) = undo.messages().next()
            && message_list::rows(self).contains(&message)
        {
            self.selection.message = Some(message);
        }
        true
    }

    pub(crate) fn dismiss_notice(&mut self) {
        self.notice = None;
    }

    /// After a change, closes the open message if it left the list, opening `neighbour` instead.
    fn follow_list(&mut self, neighbour: Option<MessageId>) {
        let Some(message) = self.selection.message else { return };
        if message_list::rows(self).contains(&message) {
            return;
        }
        self.selection.message = None;
        if let Some(next) = neighbour {
            self.open_message(next);
        }
    }

    fn report(&mut self, err: StoreError) {
        self.notice = Some(format!("Couldn't do that: {err}."));
    }
}

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests;
