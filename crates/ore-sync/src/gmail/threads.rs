//! The rest of a conversation on Gmail, which names its conversations itself: the one the
//! conversation's messages carry (`threadId`) is asked for whole. Gmail gives its messages in Spam
//! and Trash too, which are passed over, as a search of All Mail passes them. What came since sync
//! last read the history is among it: sync says that it came, once it reads so
//! ([`ChangeSet::came`]).

use ore_core::{ChangeSet, RemoteRef, ServerError, SyncScope, ThreadSearch};
use serde::Deserialize;

use super::api::{Api, cost, query};
use super::cursor::Cursor;
use super::labels::{CHAT, Labels, SPAM, TRASH};
use super::messages::{self, Message};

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
    if thread.cursors.get(&SyncScope::Account).is_some_and(|cursor| Cursor::of(cursor).is_none()) {
        // Read in words this session doesn't write: sync reads the account anew first.
        return Ok(Vec::new());
    }
    let fields = format!("messages({})", messages::header_fields());
    // Gone since it was read: there is no more of it to find.
    let Some(found) = api
        .get::<Thread>(&format!("/threads/{id}{}", query(&[("format", "full"), ("fields", &fields)])), cost::THREAD)?
    else {
        return Ok(Vec::new());
    };
    let lacking = found.messages.iter().filter(|message| {
        let passed_over = [SPAM, TRASH, CHAT].iter().any(|label| message.carries(label));
        !passed_over && !thread.known.contains(&RemoteRef::new(message.id.as_str()))
    });
    let (upserts, _) = messages::headers(lacking, labels)?;
    Ok(if upserts.is_empty() { Vec::new() } else { vec![ChangeSet { upserts, ..ChangeSet::new(SyncScope::Account) }] })
}

#[cfg(test)]
mod tests;
