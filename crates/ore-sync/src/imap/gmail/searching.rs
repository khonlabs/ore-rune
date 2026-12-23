//! Searching Gmail over IMAP by Gmail's own search words (X-GM-RAW): All Mail, and Trash and Spam
//! where the search looks there. A search of some mailboxes looks in All Mail under their labels
//! (X-GM-LABELS), and in Trash and Spam where it names them. Each folder is searched as an IMAP
//! session searches a mailbox ([`super::super::searching`]), each message listed with its labels.
//!
//! The rest of a conversation is Gmail's to say: the messages in All Mail it puts in the same one
//! (X-GM-THRID), or, for a message that came with no hint of it, those naming its Message-IDs.

use std::collections::HashSet;

use ore_core::server_search::SearchArea;
use ore_core::thread_search::related;
use ore_core::{
    ChangeSet, Header, RemoteMailboxId, SearchHits, SearchPage, ServerError, ServerSearch, SyncCursor, SyncScope,
    ThreadSearch,
};
use ore_imap::SearchKey;

use super::super::link::{Choose, Dial, Link};
use super::super::names::Name;
use super::super::searching::{Looked, Place, Synced, read_token, search_in};
use super::super::threads::{MOST, key};
use super::cursor::AccountCursor;
use super::places::{Folder, Places};
use super::reading::{list, thread_of};
use crate::gmail::query::words;

/// One page of what Gmail finds for `search`, each folder's hits to `found` as soon as they are
/// read.
pub(super) fn search<D: Dial>(
    link: &mut Link<D>,
    places: &mut Places,
    search: &ServerSearch,
    found: &mut dyn FnMut(SearchHits),
) -> Result<SearchPage, ServerError> {
    let raw = SearchKey::GmailRaw(words(&search.query, search.now, &search.tz));
    let read = search.cursors.get(&SyncScope::Account);
    let looked = |folder: Folder, mailbox: RemoteMailboxId, within: Option<SearchKey>| {
        let keys = std::iter::once(raw.clone()).chain(within).collect();
        // Gmail's own words say what files are looked for.
        Looked { synced: synced(read, folder, &mailbox), mailbox, keys, files: None, scope: SyncScope::Account }
    };
    let mut parts: Vec<(Looked, Option<Place>)> = Vec::new();
    for (folder, mailbox) in places.folders() {
        let Some(within) = within(places, &search.area, folder) else { continue };
        parts.push((looked(folder, mailbox, within), None));
    }
    if let Some(token) = &search.after {
        let places_left = read_token(token)?;
        parts.retain_mut(|(looked, place)| {
            *place = places_left.iter().find(|left| left.mailbox == looked.mailbox).cloned();
            place.is_some()
        });
    }
    search_in(link, search, parts, found, &mut |link, mailbox, validity, uids| {
        let folder =
            places.folder(mailbox).ok_or_else(|| ServerError::Refused("Gmail no longer shows it.".to_owned()))?;
        list(link, places, folder, mailbox, validity, uids)
    })
}

/// Whether a search of `area` looks in `folder`, and what it is narrowed to there: in All Mail,
/// the labels of the mailboxes it names, any of them (none to narrow it for All Mail itself).
fn within(places: &Places, area: &SearchArea, folder: Folder) -> Option<Option<SearchKey>> {
    match (area, folder) {
        (SearchArea::AllMail, Folder::All) | (SearchArea::Anywhere, _) => Some(None),
        (SearchArea::AllMail, _) => None,
        (SearchArea::Mailboxes(mailboxes), Folder::All) => {
            if mailboxes.iter().any(|mailbox| places.folder(mailbox) == Some(Folder::All)) {
                return Some(None);
            }
            let mut keys =
                mailboxes.iter().filter_map(|mailbox| places.searched_label(mailbox)).map(SearchKey::GmailLabel).rev();
            let last = keys.next()?;
            Some(Some(keys.fold(last, |later, key| SearchKey::Or(Box::new(key), Box::new(later)))))
        }
        (SearchArea::Mailboxes(mailboxes), folder) => {
            mailboxes.iter().any(|mailbox| places.folder(mailbox) == Some(folder)).then_some(None)
        }
    }
}

/// How far sync has read `folder`, as `mailbox`, by the account's cursor `read`.
fn synced(read: Option<&SyncCursor>, folder: Folder, mailbox: &RemoteMailboxId) -> Synced {
    match read.map(AccountCursor::of) {
        None => Synced::Never,
        Some(None) => Synced::Unreadable,
        Some(Some(read)) => Synced::of(read.get(folder, mailbox).cloned().map(Some)),
    }
}

/// What All Mail has of `thread` that Ore lacks, below where sync stopped reading it: the messages
/// Gmail puts in its conversation, or those naming its Message-IDs where it came with no hint.
pub(super) fn search_thread<D: Dial>(
    link: &mut Link<D>,
    places: &mut Places,
    thread: &ThreadSearch,
) -> Result<Vec<ChangeSet>, ServerError> {
    let gmails = thread.hint.as_deref().and_then(thread_of);
    let Some(key) = gmails.map(SearchKey::GmailThread).or_else(|| key(&thread.message_ids)) else {
        return Ok(Vec::new());
    };
    let Some(all_mail) = places.of_folder(Folder::All).cloned() else { return Ok(Vec::new()) };
    let selected = link.select(&all_mail, Choose::Afresh)?;
    let validity = selected.uid_validity;
    let unread_from = match synced(thread.cursors.get(&SyncScope::Account), Folder::All, &all_mail) {
        // Read under UIDs that no longer hold, or in words this session doesn't write: sync reads
        // it anew before anything in it is named.
        Synced::To { validity: read_under, .. } if read_under != validity => return Ok(Vec::new()),
        Synced::Unreadable => return Ok(Vec::new()),
        Synced::To { next, .. } => Some(next),
        Synced::Never => None,
    };
    let mut uids = link.run(|client| client.uid_search_keys(std::slice::from_ref(&key)))?.uids;
    uids.sort_unstable_by(|a, b| b.cmp(a));
    uids.dedup();
    let lacked: Vec<u32> = uids
        .into_iter()
        .filter(|&uid| unread_from.is_none_or(|next| uid < next))
        .filter(|&uid| !thread.known.contains(&Name::new(&all_mail, validity, uid).reference()))
        .take(MOST)
        .collect();
    let mut upserts: Vec<Header> = list(link, places, Folder::All, &all_mail, validity, &lacked)?;
    if gmails.is_none() {
        let kept: HashSet<_> =
            related(upserts.clone(), &thread.message_ids).into_iter().map(|header| header.reference).collect();
        upserts.retain(|header| kept.contains(&header.reference));
    }
    Ok(if upserts.is_empty() { Vec::new() } else { vec![ChangeSet { upserts, ..ChangeSet::new(SyncScope::Account) }] })
}

#[cfg(test)]
mod tests;
