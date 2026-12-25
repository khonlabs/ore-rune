//! The drafts Ore makes on Outlook, for the person to go on with on any device, or to be sent: made
//! from their RFC 5322 source ([`make`]), then looked at by the name Outlook gave each, which it
//! goes on under wherever it is moved, and once sent ([`look`]). Each is deleted only while it is a
//! draft ([`delete`]): one that another device sent meanwhile is mail.
//!
//! A request carries at most a few megabytes ([`MOST_INLINE`]): a larger message is made without its
//! files, nor the pictures its HTML shows when it is still too large, which are then added to it one
//! at a time ([`attaching`]). One that couldn't be given them all is deleted again.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ore_core::{Left, RemoteMailboxId, RemoteRef, ServerError};
use ore_mime::address::message_ids;
use ore_mime::builder::Built;
use serde::Deserialize;

use super::api::{Api, literal, query, read, segment};
use super::attaching::{self, MOST_INLINE, Part};
use super::changing::Made;
use super::messages::{Message, Property};
use crate::{SendError, Unfinished};

/// Where a message stands, as bits (PidTagMessageFlags).
const MESSAGE_FLAGS: &str = "Integer 0x0E07";
/// The bit of those that says it was handed in to be sent (MSGFLAG_SUBMIT).
const SUBMITTED: i64 = 0x4;

/// A message as requests carry it.
pub(super) struct Fitted {
    /// The message, without `parts`.
    message: Built,
    /// What it is too large with, to be added to it: its pictures, then its files.
    parts: Vec<Part>,
}

/// `message` fitted to requests, too large for one going without its files, then without its
/// pictures: refused when it is too large even so.
pub(super) fn fit(mut message: Built) -> Result<Fitted, ServerError> {
    let mut parts = Vec::new();
    if message.size() > MOST_INLINE {
        parts.extend(message.take_files().into_iter().map(Part::File));
    }
    if message.size() > MOST_INLINE {
        parts.splice(0..0, message.take_pictures().into_iter().map(Part::Picture));
    }
    if message.size() > MOST_INLINE {
        return Err(ServerError::Refused("The message is larger than Outlook takes.".to_owned()));
    }
    Ok(Fitted { message, parts })
}

/// A draft Outlook made.
pub(super) struct MadeDraft {
    /// The name Outlook keeps it under.
    pub name: RemoteRef,
    /// The draft as Outlook answered that it made it, where that is all of it: none where Ore had more to
    /// add to it, or couldn't read it.
    pub answered: Option<Message>,
}

/// Makes `fitted` a draft in `folder`, then adds its parts to it.
/// Failed, it says what may be left of it there. One whose answer never came may be there whole.
pub(super) fn make(api: &Api, folder: &RemoteMailboxId, fitted: &Fitted) -> Result<MadeDraft, Unfinished> {
    let path = format!("/me/mailFolders/{}/messages", segment(folder.as_str()));
    let source = STANDARD.encode(fitted.message.bytes()).into_bytes();
    let made = api.create(&path, "text/plain", source).and_then(|answer| {
        let Made { id } = read(&answer).map_err(|error| SendError::Uncertain(error.to_string()))?;
        let answered = read(&answer).ok().filter(|_| fitted.parts.is_empty());
        Ok(MadeDraft { name: RemoteRef::new(id), answered })
    });
    let made = made.map_err(|why| {
        let left = if matches!(why, SendError::Uncertain(_)) { Left::Unnamed } else { Left::Nothing };
        Unfinished { why, left: Some(left) }
    })?;
    match fitted.parts.iter().try_for_each(|part| attaching::attach(api, &made.name, part)) {
        Ok(()) => Ok(made),
        Err(error) => Err(Unfinished { why: SendError::TurnedBack(error), left: Some(discard(api, made.name)) }),
    }
}

/// What Outlook keeps by the name of a draft Ore made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Kept {
    /// The draft.
    Draft,
    /// The draft, handed in to be sent, and yet to go.
    Going,
    /// Mail: it was sent, under this Message-ID where Outlook says.
    Mail { message_id: Option<String> },
    /// Nothing: deleted for good, or sent a moment ago, as Outlook makes the copy in Sent once the
    /// message has gone.
    Nothing,
}

/// What Outlook keeps by the name `draft`.
pub(super) fn look(api: &Api, draft: &RemoteRef) -> Result<Kept, ServerError> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Looked {
        is_draft: bool,
        #[serde(default)]
        internet_message_id: Option<String>,
        /// The one asked for, where the message has it.
        #[serde(default)]
        single_value_extended_properties: Vec<Property>,
    }
    let flags = format!("singleValueExtendedProperties($filter=id eq {})", literal(MESSAGE_FLAGS));
    let asked = query(&[("$select", "isDraft,internetMessageId"), ("$expand", &flags)]);
    let Some(looked) = api.get::<Looked>(&format!("{}{asked}", path(draft)))? else { return Ok(Kept::Nothing) };
    if !looked.is_draft {
        let message_id = looked.internet_message_id.and_then(|id| message_ids(&id).into_iter().next());
        return Ok(Kept::Mail { message_id });
    }
    let flags = looked.single_value_extended_properties.iter().find_map(|property| property.value.as_deref());
    let is_submitted =
        flags.and_then(|flags| flags.trim().parse::<i64>().ok()).is_some_and(|flags| flags & SUBMITTED != 0);
    Ok(if is_submitted { Kept::Going } else { Kept::Draft })
}

/// Deletes `draft`, for as long as it is one and isn't being sent: what Outlook had by its name.
/// Deleted as the person deletes one, it can be brought back for a while.
pub(super) fn delete(api: &Api, draft: &RemoteRef) -> Result<Kept, ServerError> {
    let kept = look(api, draft)?;
    if kept == Kept::Draft {
        api.delete(&path(draft))?;
    }
    Ok(kept)
}

/// Deletes `draft`, not to be sent, where it can be: what is left of it.
pub(super) fn discard(api: &Api, draft: RemoteRef) -> Left {
    match delete(api, &draft) {
        Ok(Kept::Draft | Kept::Mail { .. } | Kept::Nothing) => Left::Nothing,
        Ok(Kept::Going) | Err(_) => Left::Spoiled(draft),
    }
}

/// The names of the messages in `folder` whose Message-ID is `message_id`.
pub(super) fn identified(api: &Api, folder: &str, message_id: &str) -> Result<Vec<RemoteRef>, ServerError> {
    let filter = format!("internetMessageId eq {}", literal(&format!("<{message_id}>")));
    let path = format!("/me/mailFolders/{folder}/messages{}", query(&[("$filter", &filter), ("$select", "id")]));
    let found: Vec<Made> = api.list(&path, usize::MAX)?.unwrap_or_default();
    Ok(found.into_iter().map(|found| RemoteRef::new(found.id)).collect())
}

fn path(message: &RemoteRef) -> String {
    format!("/me/messages/{}", segment(message.as_str()))
}

#[cfg(test)]
mod tests;
