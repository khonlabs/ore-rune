//! Searching Gmail, by Gmail's own search words: the query in Gmail's terms, the whole account at
//! once, or one label at a time when the search looks in mailboxes. A page lists at most its limit
//! of hits new to Ore in each part, newest first; the hits Ore holds come with them, costing
//! nothing ([`crate::searching`]). What came since sync last read the history is among them: sync says that it came, once
//! it reads so ([`ChangeSet::came`]). Under a cursor this session doesn't write, nothing is listed
//! until sync reads the account anew.

use ore_core::server_search::SearchArea;
use ore_core::{ChangeSet, SearchHits, SearchPage, ServerError, ServerSearch, SyncScope};

use super::api::Api;
use super::cursor::Cursor;
use super::labels::Labels;
use super::messages;
use super::query::words;
use crate::searching::{self, Find, Finds};

/// How many hits one listing asks Gmail for: room to pass over those Ore holds without asking
/// again.
const LISTING: &str = "100";

/// Gmail, asked for one search.
struct Finder<'a> {
    api: &'a Api,
    labels: &'a mut Labels,
    words: String,
    /// Whether mail in Spam and Trash is found, as it is where the search looks there: anywhere, or
    /// under a label.
    spam_and_trash: bool,
}

/// One page of what Gmail finds for `search`, each part's hits to `found` as soon as they are
/// read. A message is filed under those of `labels` that are places.
pub(super) fn search(
    api: &Api,
    labels: &mut Labels,
    search: &ServerSearch,
    found: &mut dyn FnMut(SearchHits),
) -> Result<SearchPage, ServerError> {
    if search.cursors.get(&SyncScope::Account).is_some_and(|cursor| Cursor::of(cursor).is_none()) {
        // Read in words this session doesn't write: sync reads the account anew first.
        return Ok(SearchPage::default());
    }
    let words = words(&search.query, search.now, &search.tz);
    let mut finder = Finder { api, labels, words, spam_and_trash: search.area != SearchArea::AllMail };
    searching::search(&mut finder, search, found)
}

impl searching::Finder for Finder<'_> {
    fn finds(&mut self, label: Option<&str>, page: Option<&str>) -> Result<Option<Finds>, ServerError> {
        let spam_and_trash = if self.spam_and_trash { "true" } else { "false" };
        let mut pairs = vec![("q", self.words.as_str()), ("includeSpamTrash", spam_and_trash), ("maxResults", LISTING)];
        pairs.extend(label.map(|label| ("labelIds", label)));
        pairs.extend(page.map(|token| ("pageToken", token)));
        let listing = messages::list_ids(self.api, &pairs)?;
        let found = listing.messages.into_iter().map(|message| Find { id: message.id, is_hit: true }).collect();
        Ok(Some(Finds { found, next: listing.next_page_token }))
    }

    fn list(&mut self, ids: &[String]) -> Result<Vec<ChangeSet>, ServerError> {
        let upserts = messages::listed(self.api, self.labels, ids)?.headers;
        let changes = ChangeSet { upserts, ..ChangeSet::new(SyncScope::Account) };
        Ok(if changes.upserts.is_empty() { Vec::new() } else { vec![changes] })
    }
}

#[cfg(test)]
mod tests;
