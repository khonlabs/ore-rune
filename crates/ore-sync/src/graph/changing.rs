//! Changing Outlook: a message's flags and folder, deleting for good, and the drafts the person
//! writes.
//!
//! A call goes in steps, a batch of messages at a time: that they were answered or forwarded first, then
//! its other flags (read, and flagged for follow-up), then the move. Outlook answers for each message
//! by itself, so each step is taken of those the last one left to go on with, and a call cut short
//! says what it did before. Ids outlive moves, so a moved message keeps its name. Doing any of it twice
//! does no more than once. Outlook keeps a message in one folder, and has no labels.
//!
//! The copy of a draft Ore lets go of is deleted only as long as it is one ([`drafts`]).
//!
//! A draft is made in Drafts ([`making`](super::making)), read and unflagged as Outlook makes one: a
//! flag is put on it after, as on any message
//! ([`Provider::flags_kept`](ore_core::Provider::flags_kept)).

use ore_core::{
    Call, DraftSave, DraftVersion, Flags, Refile, RemoteMailboxId, RemoteRef, SavedCopy, ServerError, Work,
};
use ore_mime::builder::Built;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::api::{Api, asked_again, query, read, segment};
use super::batch::Item;
use super::drafts;
use super::folders::{find_or_make_archive, is_yet_to_be};
use super::making::{fit, make};
use super::messages::done_with;
use crate::{Answered, Fate};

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
                Ok(None) => Some(Fate::Gone),
                Ok(Some(copy)) if drafts::is_as_known(&copy, known) => None,
                Ok(Some(_)) => Some(Fate::Elsewhere),
                Err(why) => Some(Fate::Refused(why)),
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
        self.ask_to_move(folder.as_str())?;
        let look = |message: &str| Item::get(format!("{message}{}", query(&[("$select", "id")])));
        self.ask(look, |_, answer| answer.is_none().then_some(Fate::Gone))?;
        if is_yet_to_be(folder) && self.fates.contains(&None) {
            self.ask_to_move(&find_or_make_archive(self.api)?)?;
        }
        for fate in &mut self.fates {
            let no_folder = || ServerError::Refused("The folder it was to go to is gone.".to_owned());
            fate.get_or_insert_with(|| Fate::Refused(no_folder()));
        }
        Ok(())
    }

    /// Asks for each message not settled yet to be moved to the folder `to` names.
    fn ask_to_move(&mut self, to: &str) -> Result<(), ServerError> {
        let destination = json!({ "destinationId": to });
        let post = |message: &str| Item::post(format!("{message}/move"), destination.clone());
        self.ask(post, |message, answer| Some(moved(message, &answer?)))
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

/// What Outlook answered of something it keeps, as it made it, moved it or was asked for it: the name it
/// goes by.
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
    let made = make(api, &save.mailbox, &fit(message.clone())?).map_err(|unmade| asked_again(unmade.why))?;
    Ok(drafts::as_saved(api, made))
}

#[cfg(test)]
mod tests;
