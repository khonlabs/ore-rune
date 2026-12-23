//! How the whole account stands on Outlook: where each message is, and whether it is read and flagged,
//! by one list of all its mail, five hundred to a page.
//!
//! Ore follows each folder by what Graph says changed in it, which it is known to leave out now and
//! then, so a message moved or read elsewhere and never named would stay wrong here for good. This is
//! asked for beside it. It is also how a message flagged on another device, older than its folder was read
//! back to, comes to show in Flagged.

use ore_core::{Flags, Progress, RemoteMailbox, RemoteRef, ServerError, Standing, Survey, SyncState};

use super::api::{Api, Got, Page, query};
use super::cursor::Cursor;
use super::folders::Cabinet;
use super::messages::Message;

/// How many messages one page of the list holds.
const LISTING: &str = "500";
/// What the list asks of each.
const FIELDS: &str = "parentFolderId,receivedDateTime,isRead,isDraft,flag";

/// How the account's mail stands in the folders Ore shows, and what Ore, which holds the account as
/// `state` says, lacks of it and should have. What a folder Ore has yet to catch up with lacks, its own
/// reading brings.
pub(super) fn survey(api: &Api, cabinet: &Cabinet, state: &SyncState) -> Result<Survey, ServerError> {
    let mut survey = Survey::default();
    let asked = [("$top", LISTING), ("$orderby", "receivedDateTime desc"), ("$select", FIELDS)];
    let mut next = Some(format!("/me/messages{}", query(&asked)));
    while let Some(at) = next.take() {
        let page: Page<Message> = match api.read(&at, None)? {
            Got::Found(page) => page,
            Got::Missing | Got::Expired => {
                return Err(ServerError::Garbled("Outlook lost its place listing the account’s mail.".to_owned()));
            }
        };
        for message in &page.value {
            let Some(folder) = message.folder() else { continue };
            // Where Ore shows none, it is gone from the mail Ore shows.
            if !cabinet.shows(api, &folder)? {
                continue;
            }
            let reference = RemoteRef::new(message.id.as_str());
            let flags = message.flags();
            if state.lacks(&reference) {
                let shows_flagged = |mailbox: &RemoteMailbox| mailbox.discarded().is_none();
                let is_flagged =
                    flags.contains(Flags::FLAGGED) && cabinet.folders(api)?.mailbox(&folder).is_some_and(shows_flagged);
                if is_flagged || is_read_back_to(message, state.mailboxes.get(&folder)) {
                    survey.lacking.push(reference.clone());
                }
            }
            survey.standings.insert(reference, Standing { mailboxes: vec![folder], flags, category: None });
        }
        next = page.next_link;
    }
    Ok(survey)
}

/// Whether `message` is of the mail its folder, read as far as `progress`, was read back to: having caught
/// up with it, Ore should have it.
fn is_read_back_to(message: &Message, progress: Option<&Progress>) -> bool {
    let read = progress.and_then(|progress| Some((Cursor::of(progress.cursor.as_ref()?)?, progress.reached_end)));
    read.is_some_and(|(cursor, reached_end)| {
        cursor.has_caught_up() && message.received().is_some_and(|received| cursor.holds(received, reached_end))
    })
}

#[cfg(test)]
mod tests;
