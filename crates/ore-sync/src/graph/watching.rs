//! Hearing that an Outlook account changed. Graph tells of changes only by calling a web address,
//! which a desktop app has none of, so the watch asks instead ([`ask_on`]), two short questions each
//! time, however many folders the account has:
//!
//! - its folders, with how many messages each holds and how many of them are unread, which say of each
//!   folder that mail came to it, went or was read;
//! - the messages changed last, wherever they lie, which say what the counts don't: that one was
//!   flagged, or a draft written on. Without them the counts still tell.
//!
//! The first counts are held against those the account's
//! sessions last listed: what changed while the watch started is news too. Exchange may count a message
//! before the folder's changes name it, so a folder that changed is told of again at the next question.

use std::collections::BTreeSet;
use std::sync::Arc;

use ore_core::{RemoteMailboxId, ServerError, SyncScope};
use serde::Deserialize;

use super::api::{Api, query};
use super::folders::{Cabinet, Folders, list_again};
use crate::watch::ask_on;
use crate::{Unwatched, Watch, WatchHandle};

/// How many of the messages changed last a question asks for: more than change between two.
const LATEST: usize = 25;

/// A watch of an Outlook account.
pub struct GraphWatch {
    api: Api,
    cabinet: Cabinet,
    /// The folders as last listed: none until it first asks.
    folders: Option<Arc<Folders>>,
    /// The messages changed last, as last listed: none until they are.
    latest: Option<Vec<Changed>>,
    /// The folders told of at the last question for the first time.
    told: BTreeSet<SyncScope>,
}

/// A message among those changed last: which version of it, and where it was then.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Changed {
    id: String,
    #[serde(default)]
    parent_folder_id: Option<String>,
    #[serde(default)]
    last_modified_date_time: Option<String>,
    #[serde(default)]
    is_read: Option<bool>,
}

impl GraphWatch {
    pub(super) fn new(api: &Api, cabinet: Cabinet) -> Self {
        Self { api: api.in_background(), cabinet, folders: None, latest: None, told: BTreeSet::new() }
    }

    /// The folders something changed in since the last question, and those told of then: they are read
    /// once more.
    fn look(&mut self) -> Result<Vec<SyncScope>, ServerError> {
        let counted = self.recount();
        let mut changed = self.look_at_latest().unwrap_or_default();
        match counted {
            Ok(counted) => changed.extend(counted),
            Err(error) if changed.is_empty() => return Err(error),
            Err(_) => {}
        }
        let news: BTreeSet<SyncScope> = changed.into_iter().map(SyncScope::Mailbox).collect();
        let told = std::mem::replace(&mut self.told, news.clone());
        Ok(told.union(&news).cloned().collect())
    }

    /// The folders that hold more or fewer messages, or unread ones, than when they were last listed,
    /// and those made since.
    fn recount(&mut self) -> Result<Vec<RemoteMailboxId>, ServerError> {
        let before = match self.folders.clone() {
            Some(before) => before,
            None => self.cabinet.folders(&self.api)?,
        };
        let now = Arc::new(list_again(&self.api, &before)?);
        let moved = now.counts.iter().filter(|(folder, counts)| before.counts.get(folder) != Some(counts));
        let moved = moved.map(|(folder, _)| folder.clone()).collect();
        self.folders = Some(now);
        Ok(moved)
    }

    /// The folders of the messages changed since they were last listed, that Ore shows. None the first
    /// time: what the account's sessions read then says how those stand.
    fn look_at_latest(&mut self) -> Result<Vec<RemoteMailboxId>, ServerError> {
        let top = LATEST.to_string();
        let asked = [
            ("$top", top.as_str()),
            ("$orderby", "lastModifiedDateTime desc"),
            ("$select", "parentFolderId,lastModifiedDateTime,isRead"),
        ];
        let latest: Vec<Changed> = self
            .api
            .list(&format!("/me/messages{}", query(&asked)), LATEST)?
            .ok_or_else(|| ServerError::Garbled("Outlook listed no messages.".to_owned()))?;
        let Some(before) = self.latest.replace(latest.clone()) else { return Ok(Vec::new()) };
        let newest = before.iter().filter_map(|message| message.last_modified_date_time.as_ref()).max();
        let is_news = |message: &&Changed| match before.iter().find(|known| known.id == message.id) {
            Some(known) => known != *message,
            // As one of them is deleted, one changed long before takes its place in the list.
            None => message.last_modified_date_time.as_ref() >= newest,
        };
        let folders = latest.iter().filter(is_news).filter_map(|message| message.parent_folder_id.as_deref());
        let folders: BTreeSet<RemoteMailboxId> = folders.map(RemoteMailboxId::new).collect();
        let shown = |folder: &RemoteMailboxId| self.folders.as_ref().is_some_and(|all| all.shows(folder) == Some(true));
        Ok(folders.into_iter().filter(shown).collect())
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
