//! What the window shows of the mail and of keeping it up to date. Most of what servers answer shows
//! nowhere: that a mailbox was read and nothing in it is new, over and over in an account with many.
//! The window is drawn again only once this changed.

use ore_core::sync::Status;
use ore_core::{MailStore, Scope};
use ore_feature_message_list::OlderMail;

use super::Syncs;

/// What the window shows, as of one moment.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Shown {
    /// The mail's revision: the same while all of it is.
    mail: u64,
    /// Where each account stands.
    accounts: Vec<Option<Status>>,
    /// How asking for the older mail the open list lacks stands.
    older: OlderMail,
}

impl Syncs {
    /// What the window shows now of the mail in `store`, its list showing `open`.
    pub(super) fn shown(&self, store: &MailStore, open: Scope) -> Shown {
        Shown {
            mail: store.revision(),
            accounts: store.accounts().iter().map(|account| self.status(account.id)).collect(),
            older: self.older_mail(store, open),
        }
    }
}

#[cfg(test)]
mod tests;
