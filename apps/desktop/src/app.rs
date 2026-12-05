use ore_core::{MailIntent, MailStore, MailboxId, MailboxRole, MessageId, StoreError, fixture};
use ore_ui::Theme;
use rune_kit::shell::PaneState;

/// The window's state. Features reach it only through their host traits (`hosts.rs`).
pub struct App {
    pub(crate) theme: Theme,
    pub(crate) store: MailStore,
    pub(crate) selection: Selection,
    /// The last thing that went wrong, shown until the person dismisses it.
    pub(crate) notice: Option<String>,
    pub(crate) sidebar: PaneState,
    /// The message list's share of the space beside the sidebar; the reader takes the rest.
    pub(crate) list_ratio: f32,
}

/// What is open. A selected message always lives in the selected mailbox.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Selection {
    pub(crate) mailbox: Option<MailboxId>,
    pub(crate) message: Option<MessageId>,
}

/// A named state for headless snapshots: its name, and how it changes the launch state.
pub(crate) type Scene = (&'static str, fn(&mut App));

/// `--snap out.png --scene reading` renders the window in that state.
pub(crate) const SCENES: &[Scene] =
    &[("reading", |s: &mut App| s.open_message(MessageId(1))), ("empty", |s: &mut App| s.open_mailbox(fixture::TRASH))];

impl App {
    /// Until accounts exist, Ore opens on the demo mailboxes with the inbox open.
    pub fn new() -> Self {
        let store = fixture::demo();
        let inbox = store.mailbox_with_role(MailboxRole::Inbox).map(|m| m.id);
        Self {
            theme: Theme::ore(),
            store,
            selection: Selection { mailbox: inbox, message: None },
            notice: None,
            sidebar: PaneState::new(240.0).range(184.0, 360.0),
            list_ratio: 0.4,
        }
    }

    pub(crate) fn open_mailbox(&mut self, mailbox: MailboxId) {
        if self.selection.mailbox != Some(mailbox) {
            self.selection = Selection { mailbox: Some(mailbox), message: None };
        }
    }

    /// Opens `message` in its mailbox and marks it read, as reading it does.
    pub(crate) fn open_message(&mut self, message: MessageId) {
        let Some(m) = self.store.message(message) else {
            return self.report(StoreError::UnknownMessage(message));
        };
        let unread = !m.read;
        self.selection = Selection { mailbox: Some(m.mailbox), message: Some(message) };
        if unread {
            self.perform(MailIntent::SetRead { message, read: true });
        }
    }

    /// Carries out `intent`. When it takes the open message out of the open mailbox (archiving
    /// it), the message that slides into its row opens next, as in every mail app.
    pub(crate) fn perform(&mut self, intent: MailIntent) {
        let neighbour = self.selection.message.and_then(|m| self.neighbour(m));
        if let Err(err) = self.store.apply(intent) {
            return self.report(err);
        }
        if let (Some(mailbox), Some(message)) = (self.selection.mailbox, self.selection.message)
            && !self.store.messages_in(mailbox).contains(&message)
        {
            self.selection.message = None;
            if let Some(next) = neighbour {
                self.open_message(next);
            }
        }
    }

    pub(crate) fn dismiss_notice(&mut self) {
        self.notice = None;
    }

    /// The message below `message` in the open mailbox, or above it when it is the last.
    fn neighbour(&self, message: MessageId) -> Option<MessageId> {
        let ids = self.store.messages_in(self.selection.mailbox?);
        let i = ids.iter().position(|m| *m == message)?;
        ids.get(i + 1).or_else(|| ids.get(i.checked_sub(1)?)).copied()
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
