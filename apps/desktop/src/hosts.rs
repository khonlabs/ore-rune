//! Each feature's host trait, implemented over [`App`]. This is the only place a feature's needs
//! meet the app's state.

use ore_core::document::{Document, Href, SourceId};
use ore_core::{MailIntent, MailStore, MessageId, Scope};
use ore_feature_message_list::{MessageList, MessageListHost};
use ore_feature_reader::{Picture, Reader, ReaderHost};
use ore_feature_sidebar::SidebarHost;
use rune::Tx;

use crate::App;

impl SidebarHost for App {
    fn store(&self) -> &MailStore {
        &self.store
    }

    fn selected_scope(&self) -> Scope {
        self.selection.scope
    }

    fn select_scope(&mut self, scope: Scope, _: &mut Tx) {
        self.open_scope(scope);
    }
}

impl MessageListHost for App {
    fn store(&self) -> &MailStore {
        &self.store
    }

    fn scope(&self) -> Scope {
        self.selection.scope
    }

    fn selected_message(&self) -> Option<MessageId> {
        self.selection.message
    }

    fn select_message(&mut self, message: MessageId, _: &mut Tx) {
        self.open_message(message);
    }

    fn message_list(&self) -> &MessageList {
        &self.message_list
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

    fn reader(&self) -> &Reader {
        &self.reader
    }

    fn reader_mut(&mut self) -> &mut Reader {
        &mut self.reader
    }

    fn document(&self, message: MessageId) -> Option<&Document> {
        self.bodies.document(message)
    }

    fn picture(&self, message: MessageId, source: SourceId) -> Picture<'_> {
        self.bodies.picture(message, source)
    }

    fn open_link(&mut self, href: &Href, tx: &mut Tx) {
        App::open_link(self, href, tx);
    }
}
