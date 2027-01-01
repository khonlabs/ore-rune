//! The accounts, as the person changes them in Settings: named, put in order, removed. Removing
//! one takes with it what the window held of it: its composers, the list and the reader on its
//! mail, its calendars, the changes to its mail kept to take back, its place in the sidebar's
//! arrangement, how the person writes from it, its password, and the logos of those who wrote to
//! it: logos aren't kept by account, so every one goes, and those still shown are asked for afresh.
//! Where the person asked, Ore's access to the account ends at its provider too ([`super::keys`]).
//! Its mail and calendars leave the file in one save, which scrubs the file of them
//! ([`super::disk`]); a password that couldn't be forgotten stays listed, and is forgotten when Ore
//! next opens.

use ore_core::filter::Criteria;
use ore_core::selection::Cause;
use ore_core::{Account, AccountEdit, AccountId, Filter, Filtered, MessageId, Scope, StoreError};
use ore_feature_composer as composer;
use ore_feature_message_list as message_list;
use ore_feature_settings::{self as settings, Removal};
use ore_ui::format;

use super::App;
use super::history::Change;
use super::keys::unrevoked;
use super::notices::Notice;

impl App {
    pub(crate) fn edit_account(&mut self, id: AccountId, edit: AccountEdit) {
        if let Err(err) = self.store.edit_account(id, edit) {
            self.report(err);
        }
    }

    /// Blocks `email` for account `id`, or unblocks it, and says so.
    pub(crate) fn block_sender(&mut self, id: AccountId, email: &str, blocked: bool) {
        let Some(account) = self.store.account(id) else { return };
        let list = account.blocking(email, blocked);
        self.edit_account(id, AccountEdit::Blocked(list));
        let said = if blocked {
            format!("Blocked {email}. New mail from them goes to Junk.")
        } else {
            format!("Unblocked {email}.")
        };
        self.notices.say(Notice::Done(said));
    }

    /// Runs `filter` on the mail account `id` already holds, and says how much it found, with Undo.
    pub(crate) fn filter_existing(&mut self, id: AccountId, filter: &Filter) {
        let stood = self.stood();
        let Filtered { found, undo } = self.store.filter_existing(id, filter, format::now());
        let what = format!("Filter applied to {}", format::counted(found, "message", "messages"));
        self.notices.say(if found == 0 {
            Notice::Done("No mail here matches the filter.".to_owned())
        } else if undo.is_empty() {
            Notice::Done(format!("{what}, which had it all done already."))
        } else {
            Notice::Changed { what, change: self.history.record(Change::Mail(undo)) }
        });
        self.follow_change(stood, Cause::Elsewhere);
    }

    /// Opens Settings on a new filter for mail from `message`'s sender, over its account's page.
    pub(crate) fn filter_like(&mut self, message: MessageId) {
        let Some(message) = self.store.message(message) else { return };
        let criteria = Criteria::from(message.from.email.trim());
        let Some(account) = self.store.account(message.account).cloned() else { return };
        self.settings.open();
        self.settings.new_filter(&account, &criteria);
    }

    pub(crate) fn move_account(&mut self, id: AccountId, position: usize) {
        if let Err(err) = self.store.move_account(id, position) {
            self.report(err);
        }
    }

    /// Removes account `id` and its mail from this computer, ending Ore's access to it at its
    /// provider too where `removal` says. What the window showed of it goes: a mailbox of its shown
    /// gives way to All Inboxes, and its messages chosen are let go, the list keeping its place at
    /// the nearest row that stays. `now` is the window's clock, for the notices of changes to its
    /// mail to close.
    pub(crate) fn remove_account(&mut self, id: AccountId, removal: Removal, now: f64) {
        // The row to go on to is one that stays: of the rows going, only those chosen count.
        let stays = |row| self.selection.contains(row) || self.store.message(row).is_some_and(|m| m.account != id);
        let stood = self.selection.stood(&message_list::chosen_rows(self).only(stays));
        composer::account_removed(self, id);
        self.forget_closed_originals();
        let Some(account) = self.store.account(id).cloned() else {
            return self.report(StoreError::UnknownAccount(id));
        };
        if let Err(err) = self.store.remove_account(id) {
            return self.report(err);
        }
        settings::forget_style(self, &account);
        // Gone from the file with its mail, in the same save.
        self.calendars.remove_account(id);
        ore_feature_calendar::follow(self);
        self.forget_secret(&account, removal);
        self.avatars.forget(&mut self.disk, format::now());
        ore_feature_accounts::refresh(self);
        let store = &self.store;
        let forgotten = self.history.forget(|change| match change {
            Change::Mail(undo) => undo.messages().all(|message| store.message(store.goes_on_as(message)).is_none()),
            Change::Send(queued) => store.queued(*queued).is_none(),
            Change::Calendar(change) => change.account == id,
        });
        for change in forgotten {
            self.notices.withdraw(change, now);
        }
        if self.arrangement.forget(id) {
            self.keep_arrangement();
        }
        ore_feature_outbox::refresh(self);
        match self.scope {
            Scope::Mailbox(mailbox) if self.store.mailbox(mailbox).is_none() => self.open_scope(Scope::AllInboxes),
            _ => self.follow_change(stood, Cause::Elsewhere),
        }
    }

    /// Forgets what signs `account`, just removed, in; and ends Ore's access to it at its provider
    /// first where `removal` says, or tells the person that it stays where this copy of Ore can't.
    fn forget_secret(&mut self, account: &Account, removal: Removal) {
        let (id, name) = (account.id, account.title());
        match removal {
            Removal::Here => self.keys.forget(id, name),
            Removal::Revoking => match self.syncs.revoker(account) {
                Some(revoker) => self.keys.forget_and_revoke(id, name, revoker),
                None => {
                    self.keys.forget(id, name);
                    self.tell(unrevoked(name));
                }
            },
        }
    }
}

#[cfg(test)]
mod tests;
