//! The sidebar, over the app's state: the mailboxes, what is read last, and where each leads.

use ore_core::sync::Status;
use ore_core::{AccountId, Carried, MailStore, MailboxId, MessageId, Scope};
use ore_feature_accounts as accounts;
use ore_feature_message_list as message_list;
use ore_feature_sidebar::{Arrangement, SidebarHost};
use ore_feature_workspace::Shows;
use rune::{Image, Tx};

use crate::App;
use crate::app::Half;

impl SidebarHost for App {
    fn store(&self) -> &MailStore {
        &self.store
    }

    fn selected_scope(&self) -> Option<Scope> {
        self.workspace.tab().has_open(Shows::List).then_some(self.scope)
    }

    fn select_scope(&mut self, scope: Scope, _: &mut Tx) {
        self.show_scope(scope);
    }

    fn arrangement(&self) -> &Arrangement {
        &self.arrangement
    }

    fn arrangement_mut(&mut self) -> &mut Arrangement {
        &mut self.arrangement
    }

    fn keep_arrangement(&mut self) {
        App::keep_arrangement(self);
    }

    fn sync_status(&self, account: AccountId) -> Option<Status> {
        self.account_status(account)
    }

    fn update_password(&mut self, account: AccountId) {
        accounts::renew(self, account);
    }

    fn conversations(&self) -> bool {
        self.choices.group_conversations
    }

    fn carried(&self) -> Option<Carried> {
        message_list::carried(self)
    }

    fn takes(&self, carried: &Carried, mailbox: MailboxId) -> bool {
        self.filing(carried, mailbox).is_some()
    }

    fn file(&mut self, carried: &Carried, mailbox: MailboxId) {
        if let Some(intent) = self.filing(carried, mailbox) {
            self.perform(intent);
        }
    }

    fn recents(&self) -> &[MessageId] {
        self.recents.messages()
    }

    fn is_reading(&self, message: MessageId) -> bool {
        self.selection.open().is_some_and(|open| self.store.conversation(open).contains(&message))
    }

    fn open_recent(&mut self, message: MessageId) {
        self.go_to(message);
    }

    fn forget_recent(&mut self, message: MessageId) {
        self.recents.forget(&self.store, message);
    }

    fn logo(&self, email: &str) -> Option<&Image> {
        App::logo(self, email)
    }

    fn shows_calendar(&self) -> bool {
        self.half() == Half::Calendar
    }

    fn show_calendar(&mut self) {
        self.show_half(Half::Calendar);
    }
}
