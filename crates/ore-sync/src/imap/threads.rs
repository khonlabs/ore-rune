//! The rest of a conversation on an IMAP server, which names no conversations: each mailbox sync
//! reads but Trash and Junk is searched for mail whose Message-ID, In-Reply-To or References field
//! names one of the conversation's ids. A header field is searched for text within it, so what that
//! finds is listed only when it is [`related`] to the conversation. A mailbox is searched as a
//! search searches it: under the UIDVALIDITY sync read it by, and only below where sync stopped,
//! mail past that being sync's to bring.

use std::collections::HashSet;

use ore_core::thread_search::related;
use ore_core::{ChangeSet, Header, RemoteMailboxId, RemoteRef, ServerError, SyncScope, ThreadSearch};
use ore_imap::SearchKey;

use super::link::{Choose, Dial, Link};
use super::names::{Cursor, Name};
use super::reading::list;
use crate::session::mailbox_scopes;

/// How many of the conversation's ids the server is asked for: the first, which each answer
/// names, and the latest ones, which the newest answers name.
const SEARCHED_IDS: usize = 4;

/// The fields a message names the conversation's ids in: its own, the one it answers, those it
/// follows on from.
const FIELDS: [&str; 3] = ["Message-ID", "In-Reply-To", "References"];

/// The most of a mailbox's finds listed, its newest.
pub(super) const MOST: usize = 50;

/// What the server has of `thread` that Ore lacks: a change set for each mailbox it was found in.
pub(super) fn search_thread<D: Dial>(link: &mut Link<D>, thread: &ThreadSearch) -> Result<Vec<ChangeSet>, ServerError> {
    let Some(key) = key(&thread.message_ids) else {
        return Ok(Vec::new());
    };
    let mut found: Vec<(RemoteMailboxId, Vec<Header>)> = Vec::new();
    let mut refusal = None;
    let mut answered = false;
    for mailbox in searched(thread) {
        match search_mailbox(link, thread, &key, &mailbox) {
            Ok(headers) => {
                answered = true;
                found.push((mailbox, headers));
            }
            // A mailbox the server won't open or search is passed over, unless it won't any.
            Err(ServerError::Refused(why)) => refusal = Some(ServerError::Refused(why)),
            Err(error) => return Err(error),
        }
    }
    if let (false, Some(refusal)) = (answered, refusal) {
        return Err(refusal);
    }
    let all = found.iter().flat_map(|(_, headers)| headers.iter().cloned()).collect();
    let kept: HashSet<RemoteRef> =
        related(all, &thread.message_ids).into_iter().map(|header| header.reference).collect();
    Ok(found
        .into_iter()
        .filter_map(|(mailbox, headers)| {
            let upserts: Vec<Header> = headers.into_iter().filter(|header| kept.contains(&header.reference)).collect();
            (!upserts.is_empty()).then(|| ChangeSet { upserts, ..ChangeSet::new(SyncScope::Mailbox(mailbox)) })
        })
        .collect())
}

/// The key that finds mail naming one of `message_ids` (its first and its latest few) in any of
/// [`FIELDS`]; none when it names none.
pub(super) fn key(message_ids: &[String]) -> Option<SearchKey> {
    let ids: Vec<&String> = message_ids.iter().filter(|id| !id.is_empty()).collect();
    let asked: Vec<&String> = if ids.len() <= SEARCHED_IDS {
        ids
    } else {
        ids[..1].iter().chain(&ids[ids.len() - (SEARCHED_IDS - 1)..]).copied().collect()
    };
    let mut keys = asked.into_iter().flat_map(|id| FIELDS.map(|field| SearchKey::Header(field, id.clone()))).rev();
    let last = keys.next()?;
    Some(keys.fold(last, |later, key| SearchKey::Or(Box::new(key), Box::new(later))))
}

/// The mailboxes sync reads but Trash and Junk, and the folders there, in the order it reads them.
fn searched(thread: &ThreadSearch) -> Vec<RemoteMailboxId> {
    let is_kept = |id: &RemoteMailboxId| {
        thread.mailboxes.iter().any(|mailbox| mailbox.id == *id && mailbox.discarded().is_none())
    };
    mailbox_scopes(&thread.mailboxes)
        .into_iter()
        .filter_map(|scope| match scope {
            SyncScope::Mailbox(mailbox) => Some(mailbox),
            SyncScope::Account => None,
        })
        .filter(is_kept)
        .collect()
}

/// The headers of what `mailbox` holds that `key` finds and Ore lacks, below where sync stopped
/// reading it: its newest [`MOST`].
fn search_mailbox<D: Dial>(
    link: &mut Link<D>,
    thread: &ThreadSearch,
    key: &SearchKey,
    mailbox: &RemoteMailboxId,
) -> Result<Vec<Header>, ServerError> {
    let selected = link.select(mailbox, Choose::Afresh)?;
    let validity = selected.uid_validity;
    let unread_from = match thread.cursors.get(&SyncScope::Mailbox(mailbox.clone())).map(Cursor::of) {
        // Read under UIDs that no longer hold, or in words this session doesn't write: sync reads
        // it anew before anything in it is named.
        Some(Some(cursor)) if cursor.validity != validity => return Ok(Vec::new()),
        Some(None) => return Ok(Vec::new()),
        Some(Some(cursor)) => Some(cursor.next),
        None => None,
    };
    let mut uids = link.run(|client| client.uid_search_keys(&[key.clone(), SearchKey::Undeleted]))?.uids;
    uids.sort_unstable_by(|a, b| b.cmp(a));
    uids.dedup();
    let lacked: Vec<u32> = uids
        .into_iter()
        .filter(|&uid| unread_from.is_none_or(|next| uid < next))
        .filter(|&uid| !thread.known.contains(&Name::new(mailbox, validity, uid).reference()))
        .take(MOST)
        .collect();
    list(link, mailbox, validity, &lacked)
}

#[cfg(test)]
mod tests;
