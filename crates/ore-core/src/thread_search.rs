//! The rest of a conversation, from its server. Sync reads each mailbox back only so far, so a
//! conversation opened may lack its older messages, or answers filed where sync has yet to read
//! back to. Once, when a conversation is opened, its account's server is asked for what it has of
//! it ([`ThreadSearch`]): by the server's own id for it where it gives one (Gmail's `threadId`,
//! Outlook's `conversationId`), else by the Message-IDs the conversation names. It looks where a
//! search of All Mail looks, in every mailbox but Trash and Junk.
//!
//! What the server has that Ore lacks comes back as change sets with no cursor, kept as a search's
//! hits are: they move no scope on, and none of the mail they bring arrived. Mail sync has yet to
//! read is left to sync. A server searched by Message-IDs may find more than the conversation (a
//! header field is searched for text within it): only the mail [`related`] to it is listed.

use std::collections::{HashMap, HashSet};

use crate::{Header, RemoteMailbox, RemoteRef, SyncCursor, SyncScope, normalize_message_id};

#[cfg(test)]
mod tests;

/// What one account's server is asked to find of a conversation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreadSearch {
    /// The server's own id for the conversation, when one of its messages carries it.
    pub hint: Option<String>,
    /// The Message-IDs the conversation names, normalised: of each message, the ones it references,
    /// the one it answers and its own, oldest message first, each once.
    pub message_ids: Vec<String>,
    /// The account's mailboxes as the store keeps them, for a server searched a mailbox at a time.
    pub mailboxes: Vec<RemoteMailbox>,
    /// How far sync has read each of the account's scopes. Mail on the server past that is new
    /// mail, sync's to bring: the search leaves what of it Ore lacks.
    pub cursors: HashMap<SyncScope, SyncCursor>,
    /// The messages Ore holds of the account: none of them is listed again.
    pub known: HashSet<RemoteRef>,
}

/// Of `headers`, those linked to `message_ids` by the Message-IDs they carry (their own, the one
/// they answer and those they reference), directly or through one another, in the order given.
pub fn related(headers: Vec<Header>, message_ids: &[String]) -> Vec<Header> {
    let mut linked: HashSet<String> =
        message_ids.iter().map(|id| normalize_message_id(id)).filter(|id| !id.is_empty()).collect();
    let mut left: Vec<(usize, Header, Vec<String>)> = headers
        .into_iter()
        .enumerate()
        .map(|(at, header)| {
            let ids = carried(&header);
            (at, header, ids)
        })
        .collect();
    let mut kept = Vec::new();
    loop {
        let (joined, rest): (Vec<_>, Vec<_>) =
            left.into_iter().partition(|(_, _, ids)| ids.iter().any(|id| linked.contains(id)));
        if joined.is_empty() {
            break;
        }
        linked.extend(joined.iter().flat_map(|(_, _, ids)| ids.iter().cloned()));
        kept.extend(joined);
        left = rest;
    }
    kept.sort_unstable_by_key(|(at, ..)| *at);
    kept.into_iter().map(|(_, header, _)| header).collect()
}

/// The Message-IDs `header` carries, normalised: its own, the one it answers, those it references.
fn carried(header: &Header) -> Vec<String> {
    let named = header.message_id.iter().chain(&header.in_reply_to).chain(&header.references);
    named.map(|id| normalize_message_id(id)).filter(|id| !id.is_empty()).collect()
}
