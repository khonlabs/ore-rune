//! Copies of drafts that uploads may have left on their servers without Ore hearing so. An upload
//! handed out may get there whatever comes of its answer: the connection is lost, the server fails
//! after keeping it, Ore closes. A copy sync then lists in Drafts, carrying the draft's id, is one
//! the draft here doesn't own up to: another of the one it has, or of one sent or thrown away
//! since. It goes from the server, rather than come back as a draft of its own
//! ([`sync`](super::sync)).
//!
//! So each draft uploaded is noted from the moment its upload is handed out, saved with the rest,
//! until the upload's answer names its copy or says there is none. One whose answer never came
//! stays in doubt until its account's Drafts has been read up to the present [`SETTLED`] after: a
//! copy left there was listed by then. From then on a copy carrying the draft's id was written
//! elsewhere. A draft Ore on another computer uploaded is never taken for a stray: a draft's id is
//! of the one computer it is written on ([`Draft::take_up`](crate::Draft::take_up) gives the draft
//! an id of its own).

use jiff::{SignedDuration, Timestamp};

use crate::{AccountId, DraftId, MailStore, MailboxRole, StoreError, SyncScope};

/// How long after an upload whose answer never came its copy may be yet to show: its server may
/// go on with it a while after the connection was lost, and list it a while after that.
const SETTLED: SignedDuration = SignedDuration::from_hours(1);

/// A draft written here by its account and id: what every copy of it on that account's server
/// carries.
pub(super) type DraftKey = (AccountId, DraftId);

/// Where a draft's uploads stand that may have left a copy no one here knows the name of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stray {
    /// One is on its way since `since`, and it alone may have: its answer tells.
    Awaited { since: Timestamp },
    /// One was never answered. The last went, or was lost, at `since`.
    InDoubt { since: Timestamp },
}

impl Stray {
    /// When the last upload that may have left a copy went.
    pub(super) fn since(self) -> Timestamp {
        match self {
            Self::Awaited { since } | Self::InDoubt { since } => since,
        }
    }
}

impl MailStore {
    /// Whether a copy of `draft` in its Drafts on `account`'s server, not known by its name, may be
    /// one an upload left there.
    pub(super) fn may_have_strayed(&self, account: AccountId, draft: &DraftId) -> bool {
        self.servers.strays.contains_key(&(account, draft.clone()))
    }

    /// Notes that an upload of the draft `key` names is handed out at `now`.
    pub(super) fn await_upload(&mut self, key: DraftKey, now: Timestamp) {
        let stray = match self.servers.strays.get(&key) {
            None | Some(Stray::Awaited { .. }) => Stray::Awaited { since: now },
            Some(Stray::InDoubt { .. }) => Stray::InDoubt { since: now },
        };
        self.set_stray(key, stray);
    }

    /// Notes that the upload of the draft `key` names, handed out before, was answered: it left no
    /// copy but the one the answer named, if any. What one before it left is in doubt still.
    pub(super) fn upload_answered(&mut self, key: DraftKey) {
        if let Some(Stray::Awaited { .. }) = self.servers.strays.get(&key) {
            self.servers.strays.remove(&key);
            self.journal.strays.insert(key);
        }
    }

    /// Notes that the answer to the upload of the draft `key` names was lost at `now`.
    pub(super) fn upload_lost(&mut self, key: DraftKey, now: Timestamp) {
        self.set_stray(key, Stray::InDoubt { since: now });
    }

    /// Notes that the answer to every upload on its way to `account`'s server was lost at `now`.
    pub(super) fn uploads_lost(&mut self, account: AccountId, now: Timestamp) {
        let awaited = |(key, stray): (&DraftKey, &Stray)| {
            (key.0 == account && matches!(stray, Stray::Awaited { .. })).then(|| key.clone())
        };
        let lost: Vec<DraftKey> = self.servers.strays.iter().filter_map(awaited).collect();
        for key in lost {
            self.upload_lost(key, now);
        }
    }

    /// `account`'s `scope` had been read up to the present by `now`: no upload to the Drafts it
    /// holds that went long enough before is in doubt any more, any copy it left having been
    /// listed.
    pub fn settle_strays(&mut self, account: AccountId, scope: &SyncScope, now: Timestamp) {
        let holds_drafts = match scope {
            SyncScope::Account => true,
            SyncScope::Mailbox(remote) => {
                self.mailbox_named(account, remote).is_some_and(|mailbox| mailbox.role == MailboxRole::Drafts)
            }
        };
        if !holds_drafts {
            return;
        }
        let settled = |key: &DraftKey, stray: &mut Stray| {
            key.0 == account && matches!(stray, Stray::InDoubt { since } if *since + SETTLED <= now)
        };
        let settled = self.servers.strays.extract_if(.., settled);
        self.journal.strays.extend(settled.map(|(key, _)| key));
    }

    /// Takes back a draft an upload of may have left a copy on `account`'s server, the last having
    /// gone at `since`, as it was saved: whatever Ore closed before hearing is in doubt.
    pub(super) fn restore_stray(
        &mut self,
        account: AccountId,
        draft: DraftId,
        since: Timestamp,
    ) -> Result<(), StoreError> {
        if self.account(account).is_none() {
            return Err(StoreError::UnknownAccount(account));
        }
        self.servers.strays.insert((account, draft), Stray::InDoubt { since });
        Ok(())
    }

    fn set_stray(&mut self, key: DraftKey, stray: Stray) {
        self.servers.strays.insert(key.clone(), stray);
        self.journal.strays.insert(key);
    }
}

#[cfg(test)]
mod tests;
