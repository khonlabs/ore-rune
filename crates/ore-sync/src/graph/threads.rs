//! The rest of a conversation on Outlook, which names its conversations itself: the messages filed
//! under the one the conversation's messages carry (`conversationId`) are listed from every folder
//! at once. Those in folders Ore doesn't show, or in Junk and Trash, are passed over, as a search
//! of All Mail passes them; so is mail Ore lacks among what sync has read of its folder, which came
//! since: new mail, sync's to bring.

use ore_core::{ChangeSet, MailboxRole, RemoteRef, ServerError, SyncScope, ThreadSearch};

use super::api::{Api, Got, Page, literal, query};
use super::folders::Folders;
use super::messages::{self, Message};
use super::reading::is_new;

/// How many messages one page of the listing holds: more than most conversations.
const LISTING: &str = "100";

/// What Outlook has of `thread` that Ore lacks, in the `folders` Ore shows: one change set of the
/// account, or none.
pub(super) fn search_thread(
    api: &Api,
    folders: &Folders,
    thread: &ThreadSearch,
) -> Result<Vec<ChangeSet>, ServerError> {
    let Some(id) = thread.hint.as_deref() else {
        return Ok(Vec::new());
    };
    // Sorted by nothing: Outlook won't sort a list filtered by a field it isn't sorted by.
    let filter = format!("conversationId eq {}", literal(id));
    let fields = messages::listed_fields();
    let mut pairs = vec![("$filter", filter.as_str()), ("$top", LISTING)];
    pairs.extend(fields.iter().map(|(name, value)| (*name, value.as_str())));
    let mut next = Some(format!("/me/messages{}", query(&pairs)));
    let mut upserts = Vec::new();
    while let Some(at) = next.take() {
        let page: Page<Message> = match api.read(&at, None)? {
            Got::Found(page) => page,
            Got::Missing | Got::Expired => break,
        };
        for message in page.value.iter().filter(|message| is_lacked(message, folders, thread)) {
            upserts.push(messages::header(message)?);
        }
        next = page.next_link;
    }
    Ok(if upserts.is_empty() { Vec::new() } else { vec![ChangeSet { upserts, ..ChangeSet::new(SyncScope::Account) }] })
}

/// Whether `message` is one of the conversation's Ore lacks and is to list: in a folder it shows
/// but Junk and Trash, and not new mail.
fn is_lacked(message: &Message, folders: &Folders, thread: &ThreadSearch) -> bool {
    let Some(folder) = message.folder().filter(|folder| folders.shows(folder)) else { return false };
    let discarded = matches!(folders.role(&folder), Some(MailboxRole::Junk | MailboxRole::Trash));
    !discarded
        && !thread.known.contains(&RemoteRef::new(message.id.as_str()))
        && !is_new(message, &folder, &thread.cursors)
}

#[cfg(test)]
mod tests;
