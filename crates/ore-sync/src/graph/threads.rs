//! The rest of a conversation on Outlook, which names its conversations itself: the messages filed
//! under the one the conversation's messages carry (`conversationId`) are listed from every folder
//! at once. Those in folders Ore doesn't list, or thrown away, are passed over, as a search of All Mail
//! passes them. New mail among them is listed too: sync says that it came
//! ([`ChangeSet::came`]).

use ore_core::{ChangeSet, RemoteMailbox, RemoteRef, ServerError, ThreadSearch};

use super::api::{Api, Got, Page, literal, query};
use super::messages::{self, Message};
use super::reading::by_folder;

/// How many messages one page of the listing holds: more than most conversations.
const LISTING: &str = "100";

/// What Outlook has of `thread` that Ore lacks: a change set for each folder it is filed in.
pub(super) fn search_thread(api: &Api, thread: &ThreadSearch) -> Result<Vec<ChangeSet>, ServerError> {
    let Some(id) = thread.hint.as_deref() else {
        return Ok(Vec::new());
    };
    // Sorted by nothing: Outlook won't sort a list filtered by a field it isn't sorted by.
    let filter = format!("conversationId eq {}", literal(id));
    let fields = messages::listed_fields();
    let mut pairs = vec![("$filter", filter.as_str()), ("$top", LISTING)];
    pairs.extend(fields.iter().map(|(name, value)| (*name, value.as_str())));
    let mut next = Some(format!("/me/messages{}", query(&pairs)));
    let mut lacked = Vec::new();
    while let Some(at) = next.take() {
        let page: Page<Message> = match api.read(&at, None)? {
            Got::Found(page) => page,
            Got::Missing | Got::Expired => break,
        };
        let known = |message: &Message| thread.known.contains(&RemoteRef::new(message.id.as_str()));
        for message in page.value.iter().filter(|message| !known(message)) {
            let kept = |mailbox: &&RemoteMailbox| {
                Some(&mailbox.id) == message.folder().as_ref() && mailbox.discarded().is_none()
            };
            let folder = thread.mailboxes.iter().find(kept);
            lacked.extend(folder.map(|folder| messages::header(message, folder.id.clone())));
        }
        next = page.next_link;
    }
    Ok(by_folder(lacked))
}

#[cfg(test)]
mod tests;
