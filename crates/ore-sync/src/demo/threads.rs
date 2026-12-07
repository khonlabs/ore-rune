//! The rest of a conversation on the demo server, which names no conversations, as an IMAP server
//! names none: the mail it keeps outside Trash and Junk that is [`related`] to the Message-IDs the
//! conversation names. What changed since the version sync has read up to that Ore lacks is new
//! mail, left for sync to bring.

use ore_core::server_search::SearchArea;
use ore_core::thread_search::related;
use ore_core::{ChangeSet, ServerError, SyncScope, ThreadSearch};

use super::reading::Age;
use super::{Kept, Server};

impl Server {
    /// What the server has of `thread` that Ore lacks, oldest first: one change set of the
    /// account, or none.
    pub(super) fn search_thread(&self, thread: &ThreadSearch) -> Result<Vec<ChangeSet>, ServerError> {
        let synced = self.synced(&thread.cursors)?;
        let mut lacked: Vec<&Kept> = self
            .messages
            .values()
            .filter(|kept| !thread.known.contains(&kept.header.reference) && !synced.is_new(kept))
            .filter(|kept| self.lies_in(kept, &SearchArea::AllMail))
            .collect();
        lacked.sort_unstable_by_key(|kept| Age::of(kept));
        let upserts = related(lacked.into_iter().map(|kept| kept.header.clone()).collect(), &thread.message_ids);
        Ok(if upserts.is_empty() {
            Vec::new()
        } else {
            vec![ChangeSet { upserts, ..ChangeSet::new(SyncScope::Account) }]
        })
    }
}

#[cfg(test)]
mod tests;
