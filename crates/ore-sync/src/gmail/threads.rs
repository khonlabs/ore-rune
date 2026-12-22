//! The rest of a conversation on Gmail, which names its conversations itself: the one the
//! conversation's messages carry (`threadId`) is asked for whole. Gmail gives its messages in Spam
//! and Trash too, which are passed over, as a search of All Mail passes them; so is what changed
//! since sync last read the history, which may be new mail, sync's to bring.

use ore_core::{ChangeSet, RemoteRef, ServerError, SyncScope, ThreadSearch};
use serde::Deserialize;

use super::api::{Api, cost, query};
use super::labels::{Labels, SPAM, TRASH};
use super::messages::{self, Message};
use super::reading::{Cursor, number};

/// A conversation as Gmail describes it: as much as the request asked for of its messages.
#[derive(Debug, Default, Deserialize)]
struct Thread {
    #[serde(default)]
    messages: Vec<Message>,
}

/// What Gmail has of `thread` that Ore lacks, filed under those of `labels` that are places: one
/// change set of the account, or none.
pub(super) fn search_thread(
    api: &Api,
    labels: &mut Labels,
    thread: &ThreadSearch,
) -> Result<Vec<ChangeSet>, ServerError> {
    let Some(id) = thread.hint.as_deref() else {
        return Ok(Vec::new());
    };
    let read_to = match thread.cursors.get(&SyncScope::Account).map(Cursor::of) {
        // Read in words this session doesn't write: sync reads the account anew first.
        Some(None) => return Ok(Vec::new()),
        Some(Some(cursor)) => Some(cursor.history),
        None => None,
    };
    let fields = format!("messages({})", messages::header_fields());
    // Gone since it was read: there is no more of it to find.
    let Some(found) = api
        .get::<Thread>(&format!("/threads/{id}{}", query(&[("format", "full"), ("fields", &fields)])), cost::THREAD)?
    else {
        return Ok(Vec::new());
    };
    let mut lacking = Vec::new();
    for message in &found.messages {
        let discarded = message.label_ids.iter().any(|label| label == SPAM || label == TRASH);
        let changed = message.history_id.as_deref().map(number).transpose()?;
        let unread = read_to.is_some_and(|read_to| changed.is_some_and(|changed| changed > read_to));
        if discarded || unread || thread.known.contains(&RemoteRef::new(message.id.as_str())) {
            continue;
        }
        lacking.push(message);
    }
    let upserts = messages::headers(lacking.iter().copied(), labels)?;
    Ok(if upserts.is_empty() { Vec::new() } else { vec![ChangeSet { upserts, ..ChangeSet::new(SyncScope::Account) }] })
}

#[cfg(test)]
mod tests;
