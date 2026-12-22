//! The sidebar, over the app's state: the mailboxes, and where each leads.

use ore_core::sync::Status;
use ore_core::{AccountId, Carried, MailStore, MailboxId, Scope};
use ore_feature_accounts as accounts;
use ore_feature_sidebar::{Arrangement, SidebarHost};
use rune::Tx;

use crate::App;

impl SidebarHost for App {
    fn store(&self) -> &MailStore {
        &self.store
    }

    fn selected_scope(&self) -> Scope {
        self.scope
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

    fn reconnect(&mut self, account: AccountId) {
        accounts::renew(self, account);
    }

    fn conversations(&self) -> bool {
        self.choices.group_conversations
    }

    fn takes(&self, carried: &Carried, mailbox: MailboxId) -> bool {
        self.filing(carried, mailbox).is_some()
    }

    fn file(&mut self, carried: &Carried, mailbox: MailboxId) {
        if let Some(intent) = self.filing(carried, mailbox) {
            self.perform_on_rows(intent);
        }
    }
}
