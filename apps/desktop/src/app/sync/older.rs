//! Older mail than the store holds, read back from the servers that hold some of what the list's
//! scope shows, a batch at a time as the person asks ([`Syncing::load_older`]). Each account keeps
//! how its asks stand; what the list shows is them all taken together ([`OlderMail`]).
//!
//! [`Syncing::load_older`]: ore_sync::Syncing::load_older

use ore_core::{AccountId, MailStore, Scope, Timestamp};
use ore_feature_message_list::OlderMail;
use ore_sync::Older;
use ore_ui::format;

use super::Syncs;
use crate::App;

impl Syncs {
    /// How asking for the older mail `scope`'s list lacks stands, taken across the accounts kept up
    /// to date whose servers hold some: loading while any of it is being read; waiting while any is
    /// yet to be asked for, so that what the other servers give still comes; failed while what was
    /// asked for couldn't be read; none when no server holds any.
    fn older_mail(&self, store: &MailStore, scope: Scope) -> OlderMail {
        let mut older = OlderMail::None;
        for (account, read) in store.older_mail(scope) {
            let Some(line) = self.lines.get(&account) else { continue };
            match line.syncing.older(&read) {
                Some(Older::Loading) => return OlderMail::Loading,
                None => older = OlderMail::Waiting,
                Some(Older::Failed(why)) => {
                    if older == OlderMail::None {
                        older = OlderMail::Failed(why.clone());
                    }
                }
            }
        }
        older
    }

    /// Asks each server holding older mail of `scope`'s for a batch of it, at `now`, unless it is
    /// being read already. One that couldn't give it is asked again only when the person asks
    /// `again`, which ends a pause first. What to tell the person of workers that stopped.
    fn load_older(&mut self, store: &mut MailStore, scope: Scope, again: bool, now: Timestamp) -> Vec<String> {
        let mut stopped: Vec<AccountId> = Vec::new();
        for (account, read) in store.older_mail(scope) {
            if stopped.contains(&account) {
                continue;
            }
            let Some(line) = self.lines.get_mut(&account) else { continue };
            let job = match (line.syncing.older(&read), again) {
                (Some(Older::Loading), _) | (Some(Older::Failed(_)), false) => continue,
                (_, true) => line.syncing.retry_older(store, read, now),
                (None, false) => line.syncing.load_older(store, read, now),
            };
            if line.hand_over(store, job, now).is_err() {
                stopped.push(account);
            }
        }
        self.stop(store, stopped, now)
    }

    /// Forgets the asks for older mail that failed, as the person turns to other mail.
    fn forget_failed_older(&mut self) {
        for line in self.lines.values_mut() {
            line.syncing.forget_failed_older();
        }
    }
}

impl App {
    /// Whether the open scope's servers hold older mail than the store does, and how asking for it
    /// stands.
    pub(crate) fn older_mail(&self) -> OlderMail {
        self.syncs.older_mail(&self.store, self.scope)
    }

    /// Asks the open scope's servers for a batch of the older mail they hold: `again` when the
    /// person asks after it failed.
    pub(crate) fn load_older(&mut self, again: bool) {
        for problem in self.syncs.load_older(&mut self.store, self.scope, again, format::now()) {
            self.tell(problem);
        }
    }

    /// The person turned to other mail: older mail that couldn't be read is theirs to ask for
    /// afresh.
    pub(crate) fn forget_failed_older(&mut self) {
        self.syncs.forget_failed_older();
    }
}

#[cfg(test)]
mod tests;
