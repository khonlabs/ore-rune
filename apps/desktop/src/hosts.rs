//! Each feature's host trait, implemented over [`App`]. This is the only place a feature's needs
//! meet the app's state.

use ore_core::{MailIntent, MailStore, MailboxId, MessageId};
use ore_feature_message_list::MessageListHost;
use ore_feature_reader::ReaderHost;
use ore_feature_sidebar::SidebarHost;
use rune::Tx;

use crate::App;

impl SidebarHost for App {
    fn store(&self) -> &MailStore {
        &self.store
    }

    fn selected_mailbox(&self) -> Option<MailboxId> {
        self.selection.mailbox
    }

    fn select_mailbox(&mut self, mailbox: MailboxId, _: &mut Tx) {
        self.open_mailbox(mailbox);
    }
}

impl MessageListHost for App {
    fn store(&self) -> &MailStore {
        &self.store
    }

    fn selected_mailbox(&self) -> Option<MailboxId> {
        self.selection.mailbox
    }

    fn selected_message(&self) -> Option<MessageId> {
        self.selection.message
    }

    fn select_message(&mut self, message: MessageId, _: &mut Tx) {
        self.open_message(message);
    }
}

impl ReaderHost for App {
    fn store(&self) -> &MailStore {
        &self.store
    }

    fn selected_message(&self) -> Option<MessageId> {
        self.selection.message
    }

    fn apply(&mut self, intent: MailIntent, _: &mut Tx) {
        self.perform(intent);
    }
}
