//! Changing Outlook: a message's flags and folder, deleting for good, drafts, and mail sent.
//!
//! A call goes in steps, a batch of messages at a time: its flags first (read, and flagged for
//! follow-up; Outlook keeps no others a client sets), then the move. Ids outlive moves, so a moved
//! message keeps its name. Doing any of it twice does no more than once, and a message Outlook no
//! longer has is passed over. Outlook keeps a message in one folder, and has no labels.
//!
//! A draft is made in Drafts from its RFC 5322 source, and the copy it replaces deleted. Mail is
//! sent from its source too, Bcc recipients named, and Outlook files it in Sent itself. A request
//! carries at most a few megabytes ([`MOST_INLINE`]): a larger message is made a draft without its
//! files, nor the pictures its HTML shows when it is still too large, which are then added to it
//! one at a time ([`attaching`]), before that draft is sent.

use std::borrow::Cow;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ore_core::{Call, DraftSave, Flags, Refile, RemoteMailboxId, RemoteRef, ServerError, Work};
use ore_mime::builder::{Built, adding_bcc, detach_files, detach_pictures};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::api::{Api, asked_again, found, literal, query, read, segment};
use super::attaching::{self, MOST_INLINE, Part};
use super::batch::{Answer, Item};
use crate::SendError;

/// Does what `call` asks of each message it names: the names it gave with new ones, should
/// Outlook rename one it moved.
pub(super) fn perform(api: &Api, call: &Call) -> Result<Vec<(RemoteRef, RemoteRef)>, ServerError> {
    let each = |item: &dyn Fn(&RemoteRef) -> Item| call.references.iter().map(item).collect::<Vec<Item>>();
    let change = match &call.work {
        Work::DeleteForever => {
            let path = |message: &RemoteRef| format!("/me/messages/{}/permanentDelete", segment(message.as_str()));
            done(api.batch(&each(&|message| Item::post_empty(path(message))))?)?;
            return Ok(Vec::new());
        }
        Work::Change(change) => change,
    };
    let to = match &change.refile {
        None => None,
        Some(Refile::To(folders)) => match folders.as_slice() {
            [folder] => Some(folder),
            _ => return Err(ServerError::Refused("Outlook keeps a message in one folder at a time.".to_owned())),
        },
        Some(Refile::Labels { .. }) => return Err(ServerError::Refused("Outlook has no labels.".to_owned())),
    };
    let path = |message: &RemoteRef| format!("/me/messages/{}", segment(message.as_str()));
    if let Some(fields) = flag_fields(change.set, change.clear) {
        done(api.batch(&each(&|message| Item::patch(path(message), fields.clone())))?)?;
    }
    let Some(folder) = to else {
        return Ok(Vec::new());
    };
    let destination = json!({ "destinationId": folder.as_str() });
    let answers = api.batch(&each(&|message| Item::post(format!("{}/move", path(message)), destination.clone())))?;
    let mut renamed = Vec::new();
    for (message, answer) in call.references.iter().zip(answers) {
        if let Some(body) = found(answer)? {
            let moved: Made = read(&body)?;
            if moved.id != message.as_str() {
                renamed.push((message.clone(), RemoteRef::new(moved.id)));
            }
        }
    }
    Ok(renamed)
}

/// What Outlook answered making something, or moving it: the name it keeps it under.
#[derive(Deserialize)]
pub(super) struct Made {
    pub id: String,
}

/// Each answer one of a batch's: none refused, a message no longer there passed over.
fn done(answers: Vec<Answer>) -> Result<(), ServerError> {
    answers.into_iter().try_for_each(|answer| found(answer).map(drop))
}

/// The fields that set the flags in `set` and clear those in `clear` that Outlook keeps: none when
/// it keeps none of them.
fn flag_fields(set: Flags, clear: Flags) -> Option<Value> {
    let mut fields = Map::new();
    let mut put = |flag: Flags, field: &str, on: Value, off: Value| {
        if set.contains(flag) {
            fields.insert(field.to_owned(), on);
        } else if clear.contains(flag) {
            fields.insert(field.to_owned(), off);
        }
    };
    put(Flags::SEEN, "isRead", json!(true), json!(false));
    put(Flags::FLAGGED, "flag", json!({ "flagStatus": "flagged" }), json!({ "flagStatus": "notFlagged" }));
    (!fields.is_empty()).then_some(Value::Object(fields))
}

/// Makes `source`, the draft `save` uploads, a draft in Drafts, flagged as it shows here, then
/// deletes the copy it replaces: the name Outlook keeps the new copy under.
pub(super) fn save_draft(api: &Api, save: &DraftSave, source: &[u8]) -> Result<RemoteRef, ServerError> {
    let draft = make(api, &save.mailbox, &fit(source)?).map_err(asked_again)?;
    // Outlook makes a draft read and unflagged.
    let set = Flags::empty().with(Flags::FLAGGED, save.flags.contains(Flags::FLAGGED));
    let clear = Flags::empty().with(Flags::SEEN, !save.flags.contains(Flags::SEEN));
    if let Some(fields) = flag_fields(set, clear) {
        done(api.batch(&[Item::patch(format!("/me/messages/{}", segment(draft.as_str())), fields)])?)?;
    }
    if let Some(replaced) = &save.replacing {
        api.delete(&format!("/me/messages/{}", segment(replaced.as_str())))?;
    }
    Ok(draft)
}

/// Has Outlook send `message` to its envelope's recipients, those its To and Cc don't name as Bcc.
/// Gives the name of the copy Outlook keeps in Sent where it is known: one sent as a draft keeps
/// the draft's, as ids outlive moves; of one sent whole, Outlook says nothing but that it took it.
pub(super) fn send(api: &Api, message: &Built) -> Result<Option<RemoteRef>, SendError> {
    let source = adding_bcc(&message.bytes, &message.envelope);
    let fitted = fit(&source).map_err(SendError::TurnedBack)?;
    if fitted.parts.is_empty() {
        api.create("/me/sendMail", "text/plain", STANDARD.encode(&fitted.source).into_bytes())?;
        return Ok(None);
    }
    // A try before this one may have left its draft: it never went, as this one goes now.
    remove_left(api, &message.message_id).map_err(SendError::TurnedBack)?;
    let draft = make(api, &RemoteMailboxId::new("drafts"), &fitted)
        .map_err(|error| SendError::TurnedBack(asked_again(error)))?;
    let sent = api.create(&format!("/me/messages/{}/send", segment(draft.as_str())), "application/json", Vec::new());
    if let Err(SendError::TurnedBack(_)) = &sent {
        // Not sent, it would linger among the person's drafts.
        api.delete(&format!("/me/messages/{}", segment(draft.as_str()))).ok();
    }
    sent.map(|_| Some(draft))
}

/// A message as requests carry it.
struct Fitted<'a> {
    /// Its source, without `parts`.
    source: Cow<'a, [u8]>,
    /// What it is too large with, to be added to it: its pictures, then its files.
    parts: Vec<Part>,
}

/// `source` fitted to requests, too large for one going without its files, then without its
/// pictures: refused when it is too large even so.
fn fit(source: &[u8]) -> Result<Fitted<'_>, ServerError> {
    let mut fitted = Fitted { source: Cow::Borrowed(source), parts: Vec::new() };
    if fitted.source.len() > MOST_INLINE
        && let Some(detached) = detach_files(&fitted.source)
    {
        fitted.source = Cow::Owned(detached.bytes);
        fitted.parts = detached.parts.into_iter().map(Part::File).collect();
    }
    if fitted.source.len() > MOST_INLINE
        && let Some(detached) = detach_pictures(&fitted.source)
    {
        fitted.source = Cow::Owned(detached.bytes);
        fitted.parts.splice(0..0, detached.parts.into_iter().map(Part::Picture));
    }
    if fitted.source.len() > MOST_INLINE {
        return Err(ServerError::Refused("The message is larger than Outlook takes.".to_owned()));
    }
    Ok(fitted)
}

/// Makes `message` a draft in `folder`, then adds its parts to it: the name Outlook keeps it
/// under. Uncertain when the answer making it never came: it may be there.
fn make(api: &Api, folder: &RemoteMailboxId, message: &Fitted) -> Result<RemoteRef, SendError> {
    let path = format!("/me/mailFolders/{}/messages", segment(folder.as_str()));
    let made: Made = read(&api.create(&path, "text/plain", STANDARD.encode(&message.source).into_bytes())?)
        .map_err(SendError::TurnedBack)?;
    let draft = RemoteRef::new(made.id);
    if let Err(error) = message.parts.iter().try_for_each(|part| attaching::attach(api, &draft, part)) {
        // Half made, it would linger in the folder: it is made again, whole, on the next try.
        api.delete(&format!("/me/messages/{}", segment(draft.as_str()))).ok();
        return Err(SendError::TurnedBack(error));
    }
    Ok(draft)
}

/// Deletes what a try to send the message with Message-ID `message_id` left in Drafts.
fn remove_left(api: &Api, message_id: &str) -> Result<(), ServerError> {
    #[derive(Deserialize)]
    struct Found {
        #[serde(default)]
        value: Vec<Made>,
    }
    let filter = format!("internetMessageId eq {}", literal(&format!("<{message_id}>")));
    let path = format!("/me/mailFolders/drafts/messages{}", query(&[("$filter", &filter), ("$select", "id")]));
    let left: Found = api.get(&path)?.unwrap_or(Found { value: Vec::new() });
    for draft in left.value {
        api.delete(&format!("/me/messages/{}", segment(&draft.id)))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
