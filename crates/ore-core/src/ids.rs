//! Local identities. Each is a number the store hands out, stable for the record's life on this
//! machine. A provider's own identities (IMAP UIDs, Gmail ids) live beside them in the sync layer,
//! never in their place.

use foldhash::{HashSet, HashSetExt};

macro_rules! id {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(pub u64);
    };
}

id!(
    /// One account: an address at a provider.
    AccountId
);
id!(
    /// One mailbox (folder or label) of one account.
    MailboxId
);
id!(
    /// One message, wherever it is filed.
    MessageId
);
id!(
    /// One conversation: the messages of one account that answer each other.
    ThreadId
);
id!(
    /// One message in the outbox, from the moment it is sent until it has gone.
    OutboxId
);

/// Each of `ids` once, where it first comes: however many a change names, as when the person chose all the
/// mail there is.
pub(crate) fn each_once(ids: impl IntoIterator<Item = MessageId>) -> impl Iterator<Item = MessageId> {
    let mut seen = HashSet::new();
    ids.into_iter().filter(move |id| seen.insert(*id))
}
