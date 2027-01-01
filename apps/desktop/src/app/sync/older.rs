//! Older mail than the store holds, read back from the servers that hold some of what the list's
//! scope shows, a batch at a time as the person asks ([`Syncing::load_older`]). Each account keeps
//! how its asks stand; what the list shows is them all taken together ([`OlderMail`]).
//!
//! [`Syncing::load_older`]: ore_sync::Syncing::load_older

use ore_core::{Behind, MailStore, Scope, Timestamp};
use ore_feature_message_list::OlderMail;
use ore_sync::Older;
use ore_ui::format;

use super::Syncs;
use crate::App;

impl Syncs {
    /// How asking for the older mail `scope`'s list lacks stands, taken across the accounts kept up
    /// to date whose servers hold some: on its way while any of it is being read, or is yet to be asked
    /// for, so that what the other servers give still comes; failed while what was asked for couldn't
    /// be read; none when no server holds any.
    pub(super) fn older_mail(&self, store: &MailStore, scope: Scope) -> OlderMail {
        let mut stands = OlderMail::None;
        for behind in store.older_mail(scope) {
            let Some(syncing) = self.mail.get(behind.account) else { continue };
            match syncing.older(&behind.scope) {
                Some(Older::Loading) | None => return OlderMail::Coming,
                Some(Older::Failed(why)) if stands == OlderMail::None => stands = OlderMail::Failed(why.clone()),
                Some(Older::Failed(_)) => {}
            }
        }
        stands
    }

    /// Asks each server for a batch of `scope`'s older mail whose mail here is short of what came at
    /// `back_to` (for none, that holds any at all), at `now`: but one that is reading some already, or
    /// that failed to. Whether it asked any.
    ///
    /// Each account is asked by how far back its own mail goes: in All Inboxes, one that gets a hundred
    /// messages a day was read a few days back when one that gets one was read a year, and without the
    /// first's the days between would show as if it had none.
    pub(super) fn load_older(
        &mut self,
        store: &mut MailStore,
        scope: Scope,
        back_to: Option<Timestamp>,
        now: Timestamp,
    ) -> bool {
        let short: Vec<Behind> = store.older_mail(scope).into_iter().filter(|b| b.is_short_of(back_to)).collect();
        let mut asked = false;
        for Behind { account, scope, .. } in short {
            self.mail.step(store, account, now, |syncing, store| {
                if syncing.older(&scope).is_some() {
                    return None;
                }
                asked = true;
                syncing.load_older(store, scope, now)
            });
        }
        asked
    }

    /// Asks again, at `now`, each server that couldn't give older mail of `scope`'s: the person asks,
    /// which ends a pause first.
    fn retry_older(&mut self, store: &mut MailStore, scope: Scope, now: Timestamp) {
        for Behind { account, scope, .. } in store.older_mail(scope) {
            self.mail.step(store, account, now, |syncing, store| match syncing.older(&scope) {
                Some(Older::Failed(_)) => syncing.retry_older(store, scope, now),
                Some(Older::Loading) | None => None,
            });
        }
    }

    /// Forgets the asks for older mail that failed, as the person turns to other mail.
    fn forget_failed_older(&mut self) {
        for (_, syncing) in self.mail.all_mut() {
            syncing.forget_failed_older();
        }
    }
}

impl App {
    /// Whether the open scope's servers hold older mail than the store does, and how asking for it
    /// stands.
    pub(crate) fn older_mail(&self) -> OlderMail {
        self.syncs.older_mail(&self.store, self.scope)
    }

    /// Asks for a batch of the older mail the open scope lacks of what came since `back_to`, or of any
    /// at all, from each server that can give some. Whether it asked any.
    pub(crate) fn load_older(&mut self, back_to: Option<Timestamp>) -> bool {
        self.syncs.load_older(&mut self.store, self.scope, back_to, format::now())
    }

    /// Asks the open scope's servers again for the older mail they couldn't give: the person asked.
    pub(crate) fn retry_older(&mut self) {
        self.syncs.retry_older(&mut self.store, self.scope, format::now());
    }

    /// The person turned to other mail: older mail that couldn't be read is theirs to ask for
    /// afresh.
    pub(crate) fn forget_failed_older(&mut self) {
        self.syncs.forget_failed_older();
    }
}

#[cfg(test)]
mod tests;
