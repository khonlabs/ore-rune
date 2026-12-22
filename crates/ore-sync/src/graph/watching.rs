//! Hearing that an Outlook account changed. Graph tells of changes only by calling a web address,
//! which a desktop app has none of, so the watch asks instead ([`ask_on`]): each time it reads how
//! many messages each folder Ore shows holds, and how many of them are unread, and tells of each
//! folder whose counts moved since it last asked. A few small questions, in one batch for every
//! twenty folders, are all a quiet account costs. A folder gone since they were listed has them
//! listed again on the next question.

use std::collections::HashMap;

use ore_core::{RemoteMailboxId, ServerError, SyncScope};
use serde::Deserialize;

use super::api::{Api, found, query, read, segment};
use super::batch::Item;
use super::folders;
use crate::watch::ask_on;
use crate::{Unwatched, Watch, WatchHandle};

/// How many messages a folder holds, and how many of them are unread: what moves when mail comes,
/// goes or is read anywhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Counts {
    #[serde(default)]
    total_item_count: u64,
    #[serde(default)]
    unread_item_count: u64,
}

/// A watch of an Outlook account.
pub struct GraphWatch {
    api: Api,
    /// The folders it asks about, as last listed: none until they are listed, or after one went.
    folders: Option<Vec<RemoteMailboxId>>,
    /// Each folder's counts when last asked.
    counts: HashMap<RemoteMailboxId, Counts>,
}

impl GraphWatch {
    pub(super) fn new(api: Api) -> Self {
        Self { api, folders: None, counts: HashMap::new() }
    }

    /// The folders whose counts moved since the last question; none the first time a folder is
    /// asked about.
    fn look(&mut self) -> Result<Vec<SyncScope>, ServerError> {
        let watched = match self.folders.take() {
            Some(watched) => watched,
            None => folders::list(&self.api)?.mailboxes.into_iter().map(|mailbox| mailbox.id).collect(),
        };
        let items: Vec<Item> = watched
            .iter()
            .map(|folder| {
                let fields = query(&[("$select", "totalItemCount,unreadItemCount")]);
                Item::get(format!("/me/mailFolders/{}{fields}", segment(folder.as_str())))
            })
            .collect();
        let mut moved = Vec::new();
        let mut all_there = true;
        for (folder, answer) in watched.iter().zip(self.api.batch(&items)?) {
            let Some(body) = found(answer)? else {
                all_there = false;
                continue;
            };
            let counts: Counts = read(&body)?;
            if self.counts.insert(folder.clone(), counts).is_some_and(|before| before != counts) {
                moved.push(SyncScope::Mailbox(folder.clone()));
            }
        }
        if all_there {
            self.folders = Some(watched);
        }
        Ok(moved)
    }
}

impl Watch for GraphWatch {
    fn watch(&mut self, handle: &WatchHandle, news: &mut dyn FnMut(SyncScope)) -> Unwatched {
        // The first question is asked at once: what the counts are when the watch starts.
        handle.want();
        ask_on(handle, news, || self.look())
    }
}

#[cfg(test)]
mod tests;
