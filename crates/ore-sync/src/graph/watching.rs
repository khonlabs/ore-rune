//! Hearing that an Outlook account changed. Graph tells of changes only by calling a web address,
//! which a desktop app has none of, so the watch asks instead: every [`ASK_EVERY`] it reads how
//! many messages each folder Ore shows holds, and how many of them are unread, and tells of each
//! folder whose counts moved since it last asked. A few small questions, in one batch for every
//! twenty folders, are all a quiet account costs. A folder gone since they were listed has them
//! listed again on the next question.

use std::collections::HashMap;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

use ore_core::{RemoteMailboxId, ServerError, SyncScope};
use ore_net::stream::HangUp;
use serde::Deserialize;

use super::api::{Api, found, query, read, segment};
use super::batch::Item;
use super::folders;
use crate::{Stop, Unwatched, Watch};

/// How long a watch waits between questions: new mail comes within it, at the cost of a few small
/// requests each time.
const ASK_EVERY: Duration = Duration::from_secs(45);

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
    /// How long it waits between questions.
    every: Duration,
    /// The folders it asks about, as last listed: none until they are listed, or after one went.
    folders: Option<Vec<RemoteMailboxId>>,
    /// Each folder's counts when last asked.
    counts: HashMap<RemoteMailboxId, Counts>,
}

impl GraphWatch {
    pub(super) fn new(api: Api) -> Self {
        Self { api, every: ASK_EVERY, folders: None, counts: HashMap::new() }
    }

    /// The folders whose counts moved since the last question; none the first time a folder is
    /// asked about.
    fn look(&mut self) -> Result<Vec<RemoteMailboxId>, ServerError> {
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
                moved.push(folder.clone());
            }
        }
        if all_there {
            self.folders = Some(watched);
        }
        Ok(moved)
    }
}

impl Watch for GraphWatch {
    fn watch(&mut self, stop: &Stop, news: &mut dyn FnMut(SyncScope)) -> Unwatched {
        let (hang_up, hung_up) = mpsc::channel();
        // Sending fails only once the watch has ended: nothing waits to be hung up then.
        stop.hang_up_with(HangUp::new(move || hang_up.send(()).unwrap_or_default()));
        // The first question is asked at once: what the counts are when the watch starts.
        let mut wait = Duration::ZERO;
        loop {
            match hung_up.recv_timeout(wait) {
                Err(RecvTimeoutError::Timeout) => {}
                Ok(()) | Err(RecvTimeoutError::Disconnected) => return Unwatched::Stopped,
            }
            match self.look() {
                Ok(moved) => moved.into_iter().for_each(|folder| news(SyncScope::Mailbox(folder))),
                Err(err) => return Unwatched::Failed(err),
            }
            wait = self.every;
        }
    }
}

#[cfg(test)]
mod tests;
