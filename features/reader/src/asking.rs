//! What the reader asks of the person, one thing at a time: a question or a menu, over the window.
//! The window's keys wait while it asks, so what it asks ends with what it is about. A message can
//! go while it does: deleted on the person's phone, or with its account.

use ore_core::MessageId;
use ore_core::document::LinkCheck;
use rune::PointerPress;

use crate::files::{FileCheck, FileMenu};
use crate::menu::MessagesMenu;
use crate::triage::{self, Command};
use crate::{ReaderHost, chosen, whole_rows};

/// What the reader asks of the person, one thing at a time.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Asking {
    /// Whether to open a link in this message that could mislead them.
    OpenLink(MessageId, LinkCheck),
    /// Whether to open a file that could harm them.
    OpenFile(FileCheck),
    /// What to do with a file: its context menu is open.
    FileMenu(FileMenu),
    /// Where to move the chosen messages, whichever they are when the person says: the Move to…
    /// menu is open.
    MoveTo,
    /// Which labels the chosen messages wear: the Label as… menu is open.
    LabelAs,
    /// Until when to snooze the chosen messages: the Snooze menu is open.
    Snooze,
    /// Until when to snooze these messages, a row's: its Snooze menu is open, under its button.
    SnoozeAt(Vec<MessageId>, PointerPress),
    /// Whether to delete these messages for good.
    DeleteForever(Vec<MessageId>),
    /// What to do with messages in the list: their context menu is open.
    Menu(MessagesMenu),
    /// Whether to leave the list this message came from.
    Unsubscribe(MessageId),
}

impl Asking {
    /// Whether it still shows, and so can be answered: every kind says what it is about.
    fn stands<H: ReaderHost>(&self, host: &H) -> bool {
        let store = host.store();
        let held = |messages: &[MessageId]| messages.iter().any(|&message| store.message(message).is_some());
        match self {
            Self::OpenLink(message, _) => held(&[*message]),
            Self::OpenFile(check) => check.file(store).is_some(),
            Self::FileMenu(menu) => menu.is_held(store),
            Self::MoveTo => offered(host, Command::MoveTo),
            Self::LabelAs => offered(host, Command::LabelAs),
            Self::Snooze => offered(host, Command::Snooze),
            Self::SnoozeAt(messages, _) | Self::DeleteForever(messages) => held(messages),
            Self::Menu(menu) => held(menu.messages()),
            Self::Unsubscribe(message) => held(&[*message]) && host.unsubscribe(*message).is_some(),
        }
    }

    /// Calls each message it is about as `now` calls it, so it goes on being about the one that took
    /// its place.
    pub(crate) fn rename(&mut self, now: impl Fn(MessageId) -> MessageId) {
        match self {
            Self::OpenLink(message, _) | Self::Unsubscribe(message) => *message = now(*message),
            Self::OpenFile(check) => check.rename(now),
            Self::FileMenu(menu) => menu.rename(now),
            Self::Menu(menu) => menu.rename(now),
            Self::SnoozeAt(messages, _) | Self::DeleteForever(messages) => {
                messages.iter_mut().for_each(|message| *message = now(*message));
            }
            Self::MoveTo | Self::LabelAs | Self::Snooze => {}
        }
    }
}

/// Whether `command`, whose menu is open, can still be run on the chosen messages.
fn offered<H: ReaderHost>(host: &H, command: Command) -> bool {
    let chosen = chosen(host);
    triage::offer(host.store(), host.keyboard().keymap, command, &chosen, &whole_rows(host, &chosen)).enabled
}

/// Ends what the reader asks once what it is about is gone, as any change to the store may have
/// taken it. Whether it did.
pub fn follow_store<H: ReaderHost>(host: &mut H) -> bool {
    let ended = host.reader().asking.as_ref().is_some_and(|asking| !asking.stands(host));
    if ended {
        host.reader_mut().stop_asking();
    }
    ended
}

#[cfg(test)]
mod tests;
