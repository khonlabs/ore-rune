//! Changing Outlook: a message's flags and folder, deleting for good, drafts, and mail sent.
//!
//! A call goes in steps, a batch of messages at a time: that they were answered or forwarded first, then
//! its other flags (read, and flagged for follow-up), then the move. Outlook answers for each message
//! by itself, so each step is taken of those the last one left to go on with, and a call cut short
//! says what it did before. Ids outlive moves, so a moved message keeps its name. Doing any of it twice
//! does no more than once. Outlook keeps a message in one folder, and has no labels.
//!
//! The copy of a draft Ore lets go of is deleted only as long as it is one ([`drafts`]).
//!
//! A draft is made in Drafts from its RFC 5322 source, read and unflagged as Outlook makes one: a
//! flag is put on it after, as on any message
//! ([`Provider::flags_kept`](ore_core::Provider::flags_kept)). Mail is sent from its source too, Bcc
//! recipients named, and Outlook files it in Sent itself. A request carries at most a few megabytes
//! ([`MOST_INLINE`]): a larger message is made a draft without its files, nor the pictures its HTML
//! shows when it is still too large, which are then added to it one at a time ([`attaching`]),
//! before that draft is sent.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ore_core::{
    Call, DraftSave, DraftVersion, Flags, Refile, RemoteMailboxId, RemoteRef, SavedCopy, ServerError, Work,
};
use ore_mime::builder::Built;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::api::{Api, asked_again, literal, query, read, segment};
use super::attaching::{self, MOST_INLINE, Part};
use super::batch::Item;
use super::drafts;
use super::messages::done_with;
use crate::{Answered, Fate, SendError};

/// Does what `call` asks of each message it names, a step of it at a time: what became of each, as far
/// as it came.
pub(super) fn perform(api: &Api, call: &Call) -> Answered {
    let (messages, from) = (&call.references, call.from.as_ref());
    let mut steps = Steps { api, messages, from, fates: vec![None; messages.len()] };
    let rest = steps.take(&call.work).err();
    let told = call.references.iter().cloned().zip(steps.fates);
    Answered { each: told.filter_map(|(message, fate)| Some((message, fate?))).collect(), rest }
}

/// The steps of a call, each asked of the messages the ones before it left unsettled.
struct Steps<'a> {
    api: &'a Api,
    messages: &'a [RemoteRef],
    /// The folder they are to be moved out of.
    from: Option<&'a RemoteMailboxId>,
    /// What became of each message, once that is known.
    fates: Vec<Option<Fate>>,
}

impl Steps<'_> {
    /// Takes the steps `work` comes to. An error is what kept those left unsettled from being done.
    fn take(&mut self, work: &Work) -> Result<(), ServerError> {
        let change = match work {
            Work::Change(change) => change,
            Work::DeleteForever => {
                let delete = |message: &str| Item::post_empty(format!("{message}/permanentDelete"));
                return self.ask(delete, |_, answer| Some(answer.map_or(Fate::Gone, |_| Fate::DONE)));
            }
            Work::LetGo(known) => return self.let_go(known.as_ref()),
        };
        let to = match &change.refile {
            None => None,
            Some(Refile::To(folders)) => match folders.as_slice() {
                [folder] => Some(folder),
                _ => return Err(ServerError::Refused("Outlook keeps a message in one folder at a time.".to_owned())),
            },
            Some(Refile::Labels { .. }) => return Err(ServerError::Refused("Outlook has no labels.".to_owned())),
        };
        if let Some(done) = done_with(change.set) {
            self.note(&done)?;
        }
        // Outlook answers a change with the message as it is then, and so with where it is.
        let from = self.from;
        let settle = |_: &RemoteRef, answer: Option<Vec<u8>>| match answer {
            Some(message) => to.and_then(|to| lying(&message, from, to)),
            None => Some(Fate::Gone),
        };
        match (flag_fields(change.set, change.clear), to) {
            (Some(fields), _) => self.ask(|message| Item::patch(message.to_owned(), fields.clone()), settle)?,
            (None, Some(_)) => {
                let look = query(&[("$select", "parentFolderId")]);
                self.ask(|message| Item::get(format!("{message}{look}")), settle)?;
            }
            (None, None) => {}
        }
        if let Some(folder) = to {
            self.move_to(folder)?;
        }
        for fate in &mut self.fates {
            fate.get_or_insert(Fate::DONE);
        }
        Ok(())
    }

    /// Deletes the copies of drafts the messages are, each as long as it is one Ore knows in version
    /// `known`: what was sent or written on elsewhere goes by the same id, and is left. Deleted so rather
    /// than for good, a draft written on in the moment between is where Outlook has what was deleted
    /// recovered from.
    fn let_go(&mut self, known: Option<&DraftVersion>) -> Result<(), ServerError> {
        let ids: Vec<&str> = self.messages.iter().map(RemoteRef::as_str).collect();
        for (fate, found) in self.fates.iter_mut().zip(drafts::read_whole(self.api, &ids)?) {
            *fate = match found {
                None => Some(Fate::Gone),
                Some(copy) if drafts::is_as_known(&copy, known) => None,
                Some(_) => Some(Fate::Elsewhere),
            };
        }
        let delete = |message: &str| Item::delete(message.to_owned());
        self.ask(delete, |_, answer| Some(answer.map_or(Fate::Gone, |_| Fate::DONE)))
    }

    /// Has Outlook keep `done`, what was done with the messages last. It goes by itself, as Outlook may
    /// refuse it of mail that came, which Microsoft's pages don't agree on: that keeps nothing else
    /// from being done, and Ore's own mark stays ([`Provider::flags_unsaid`](ore_core::Provider::flags_unsaid)).
    fn note(&mut self, done: &Value) -> Result<(), ServerError> {
        let paths = self.messages.iter().map(path);
        let items: Vec<Item> = paths.map(|message| Item::patch(message, done.clone())).collect();
        self.api.each(&items, |index, outcome| {
            if outcome == Ok(None) {
                self.fates[index] = Some(Fate::Gone);
            }
        })
    }

    /// Moves each message to `folder`. Outlook answers a move the same whether it keeps the message no
    /// more or the folder, so a message it couldn't find one of is asked for by itself.
    fn move_to(&mut self, folder: &RemoteMailboxId) -> Result<(), ServerError> {
        let destination = json!({ "destinationId": folder.as_str() });
        let post = |message: &str| Item::post(format!("{message}/move"), destination.clone());
        self.ask(post, |message, answer| Some(moved(message, &answer?)))?;
        let look = |message: &str| Item::get(format!("{message}{}", query(&[("$select", "id")])));
        self.ask(look, |_, answer| {
            let no_folder = || Fate::Refused(ServerError::Refused("The folder it was to go to is gone.".to_owned()));
            Some(answer.map_or(Fate::Gone, |_| no_folder()))
        })
    }

    /// Asks what `item` makes of the path of each message not settled yet, and settles it as `settle`
    /// makes of the answer, none when Outlook has nothing there; or as refused, when it was.
    fn ask(
        &mut self,
        item: impl Fn(&str) -> Item,
        settle: impl Fn(&RemoteRef, Option<Vec<u8>>) -> Option<Fate>,
    ) -> Result<(), ServerError> {
        let open: Vec<usize> = (0..self.messages.len()).filter(|&at| self.fates[at].is_none()).collect();
        let items: Vec<Item> = open.iter().map(|&at| item(&path(&self.messages[at]))).collect();
        self.api.each(&items, |index, outcome| {
            let at = open[index];
            self.fates[at] = match outcome {
                Ok(answer) => settle(&self.messages[at], answer),
                Err(why) => Some(Fate::Refused(why)),
            };
        })
    }
}

/// The path Outlook keeps `message` at.
fn path(message: &RemoteRef) -> String {
    format!("/me/messages/{}", segment(message.as_str()))
}

/// What becomes of a message to be moved out of folder `from` into `to`, for where `message`, as Outlook
/// describes it, says it is: none when it is still to be moved. A try before this one may have moved
/// it, and what comes to lie anywhere else was put there since.
fn lying(message: &[u8], from: Option<&RemoteMailboxId>, to: &RemoteMailboxId) -> Option<Fate> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Lying {
        parent_folder_id: Option<String>,
    }
    let lying: Lying = match read(message) {
        Ok(lying) => lying,
        Err(unread) => return Some(Fate::Refused(unread)),
    };
    let folder = lying.parent_folder_id?;
    if folder == to.as_str() {
        return Some(Fate::DONE);
    }
    from.is_some_and(|from| from.as_str() != folder).then_some(Fate::Elsewhere)
}

/// What became of `message`, which Outlook answered a move of with `answer`.
fn moved(message: &RemoteRef, answer: &[u8]) -> Fate {
    match read::<Made>(answer) {
        Ok(made) => Fate::Done { renamed: (made.id != message.as_str()).then(|| RemoteRef::new(made.id)) },
        Err(unread) => Fate::Refused(unread),
    }
}

/// What Outlook answered making something, or moving it: the name it keeps it under.
#[derive(Deserialize)]
pub(super) struct Made {
    pub id: String,
}

/// The fields that set the flags in `set` and clear those in `clear` that Outlook keeps as fields of a
/// message: none when it keeps none of them so.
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

/// Makes `message`, the draft `save` uploads, a draft in Drafts, read and unflagged: the copy Outlook
/// keeps, in the version it is once its files are on it.
pub(super) fn save_draft(api: &Api, save: &DraftSave, message: &Built) -> Result<SavedCopy, ServerError> {
    let made = make(api, &save.mailbox, &fit(message.clone())?).map_err(asked_again)?;
    Ok(drafts::as_saved(api, made))
}

/// Has Outlook send `message` to its envelope's recipients, those its To and Cc don't name as Bcc.
/// Gives the name of the copy Outlook keeps in Sent where it is known: one sent as a draft keeps
/// the draft's, as ids outlive moves; of one sent whole, Outlook says nothing but that it took it.
pub(super) fn send(api: &Api, message: &Built) -> Result<Option<RemoteRef>, SendError> {
    let fitted = fit(message.senders_copy()).map_err(SendError::TurnedBack)?;
    if fitted.parts.is_empty() {
        api.create("/me/sendMail", "text/plain", STANDARD.encode(fitted.message.bytes()).into_bytes())?;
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
struct Fitted {
    /// The message, without `parts`.
    message: Built,
    /// What it is too large with, to be added to it: its pictures, then its files.
    parts: Vec<Part>,
}

/// `message` fitted to requests, too large for one going without its files, then without its
/// pictures: refused when it is too large even so.
fn fit(mut message: Built) -> Result<Fitted, ServerError> {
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

/// Makes `fitted` a draft in `folder`, then adds its parts to it: the name Outlook keeps it under.
/// Uncertain when the answer making it never came: it may be there.
fn make(api: &Api, folder: &RemoteMailboxId, fitted: &Fitted) -> Result<RemoteRef, SendError> {
    let path = format!("/me/mailFolders/{}/messages", segment(folder.as_str()));
    let made: Made = read(&api.create(&path, "text/plain", STANDARD.encode(fitted.message.bytes()).into_bytes())?)
        .map_err(SendError::TurnedBack)?;
    let draft = RemoteRef::new(made.id);
    if let Err(error) = fitted.parts.iter().try_for_each(|part| attaching::attach(api, &draft, part)) {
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
