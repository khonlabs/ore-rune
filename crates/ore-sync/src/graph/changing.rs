//! Changing Outlook: a message's flags and folder, deleting for good, and the drafts the person
//! writes.
//!
//! A call goes in steps, a batch of messages at a time: its flags first (read, and flagged for
//! follow-up; Outlook keeps no others a client sets), then the move. Ids outlive moves, so a moved
//! message keeps its name. Doing any of it twice does no more than once, and a message Outlook no
//! longer has is passed over. Outlook keeps a message in one folder, and has no labels.
//!
//! A draft is made in Drafts ([`making`](super::making)), read and unflagged as Outlook makes one: a
//! flag is put on it after, as on any message
//! ([`Provider::flags_kept`](ore_core::Provider::flags_kept)).

use ore_core::{Call, DraftSave, Flags, Refile, RemoteRef, ServerError, Work};
use ore_mime::builder::Built;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::api::{Api, Outcome, asked_again, read, segment};
use super::batch::Item;
use super::making::{fit, make};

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
        if let Some(body) = answer? {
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
fn done(answers: Vec<Outcome>) -> Result<(), ServerError> {
    answers.into_iter().try_for_each(|answer| answer.map(drop))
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

/// Makes `message`, the draft `save` uploads, a draft in Drafts: the name Outlook keeps it under,
/// read and unflagged.
pub(super) fn save_draft(api: &Api, save: &DraftSave, message: &Built) -> Result<RemoteRef, ServerError> {
    make(api, &save.mailbox, &fit(message.clone())?).map_err(|unmade| asked_again(unmade.why))
}

#[cfg(test)]
mod tests;
