//! Changing Gmail: a message's flags and labels, Trash, drafts, and mail sent.
//!
//! Each change is said with labels: Unread and Starred are flags, the rest file a message, Spam and
//! Trash among them. A call puts the same labels on each message it names and takes the same ones
//! off, in one request: Gmail's `modify` for one message, its `batchModify` for more, up to
//! [`MOST_AT_ONCE`]. Never in requests side by side: Gmail files conversations as well as messages,
//! and takes a label off a conversation only when the last of its messages carrying it loses it.
//! Requests run side by side each find the others' messages still carrying the label, so a
//! conversation all of whose messages were archived stays in Gmail's Inbox, which lists
//! conversations. Gmail alone files messages in Sent and Drafts, so those are left out. Doing any
//! of it twice does no more than once, and a message Gmail no longer has is passed over: when Gmail
//! turns a call down, it is asked which of the messages it still has, and the call asked again of
//! those. A label deleted on Gmail since is on none of them any more, so taking it off is done
//! already, while putting it on can't be: that turns the call down.
//!
//! Deleting for good deletes a draft at once, as Gmail's own page discards one. Any other message
//! goes to Trash, out of Spam and the Inbox, and Gmail empties Trash after 30 days: Ore isn't let
//! delete mail itself (see [`SCOPES`](super::SCOPES)). The copy of a draft Ore lets go of is
//! deleted only as a draft: once sent, it is mail the person has.
//!
//! A draft is kept in Gmail's own drafts, each save as a draft of its own rather than over the one
//! before (`drafts.update`): Gmail would give it a new message id all the same, and write over what
//! the person changed in it elsewhere. Gmail stars none it is given: a star is put on it after, as
//! on any message ([`Provider::flags_kept`](ore_core::Provider::flags_kept)). A reply, drafted or
//! sent, joins the conversation of the message it answers, which Gmail finds by its Message-ID, or
//! else of an earlier one it names.
//! Gmail files what it sends in Sent itself, Bcc recipients named, under a Message-ID of its own in
//! place of the one the message came with: its copy is known by the name its answer gives.

use std::collections::HashMap;
use std::slice;

use ore_core::{Call, Change, Refile, RemoteMailboxId, RemoteRef, ServerError, Work};
use ore_mime::builder::Built;
use ore_mime::message::HeaderSummary;
use serde::Deserialize;
use serde_json::{Value, json};

use super::api::{Api, asked_again, cost, query, read};
use super::labels::{self, DRAFT, INBOX, Label, Labels, SPAM, TRASH};
use super::messages::{self, Message};
use super::query::message_ids;
use super::uploading::upload;
use crate::{Answered, Fate, SendError};

/// How many drafts one page of them lists: the most Gmail lists at once.
const DRAFTS_PAGE: &str = "500";

/// The most messages one request changes: the most `batchModify` takes.
const MOST_AT_ONCE: usize = 1000;

/// How many of the messages a reply names besides the one it answers its conversation is looked for
/// by: the last ones, which its conversation is likeliest to have.
const EARLIER: usize = 20;

/// Does what `call` asks of each message it names. `labels` are the account's: a message moved is
/// taken out of every one of them it isn't moved to.
pub(super) fn perform(api: &Api, labels: &mut Labels, call: &Call) -> Answered {
    let done = match &call.work {
        Work::Change(change) => relabel(api, labels, change, &call.references),
        Work::DeleteForever => delete(api, labels, &call.references),
        Work::LetGo(_) => {
            return match let_go(api, &call.references) {
                Ok(each) => Answered { each, rest: None },
                Err(why) => Answered { each: Vec::new(), rest: Some(why) },
            };
        }
    };
    // Gmail never renames a message.
    Answered::as_one(call, done.map(|()| Vec::new()))
}

/// Makes `change` of each of `messages`.
fn relabel(
    api: &Api,
    labels: &mut Labels,
    change: &Change<RemoteMailboxId>,
    messages: &[RemoteRef],
) -> Result<(), ServerError> {
    Relabel::of(change, labels.listed()?).put_on(api, labels, messages)
}

/// Deletes each of `messages` for good, as far as Gmail lets Ore: a draft at once, any other by way
/// of Trash.
fn delete(api: &Api, labels: &mut Labels, messages: &[RemoteRef]) -> Result<(), ServerError> {
    let others = delete_drafts(api, messages)?;
    let thrown_away = Relabel { add: vec![TRASH.to_owned()], remove: vec![SPAM.to_owned(), INBOX.to_owned()] };
    thrown_away.put_on(api, labels, &others)
}

/// Deletes those of `messages`, copies of drafts, that are drafts still, and says what became of
/// each: one that is there and is none any more was sent, and is no copy to throw away.
fn let_go(api: &Api, messages: &[RemoteRef]) -> Result<Vec<(RemoteRef, Fate)>, ServerError> {
    let others = delete_drafts(api, messages)?;
    let fate = |there: Option<Message>| match there {
        None => Fate::Gone,
        Some(there) if there.carries(DRAFT) => {
            Fate::Refused(ServerError::Garbled("Gmail has a draft it doesn’t list yet.".to_owned()))
        }
        Some(_) => Fate::Elsewhere,
    };
    let there = messages::standing(api, &others)?.into_iter().map(fate);
    let left: HashMap<&RemoteRef, Fate> = others.iter().zip(there).collect();
    let fate = |message| (RemoteRef::clone(message), left.get(message).cloned().unwrap_or(Fate::DONE));
    Ok(messages.iter().map(fate).collect())
}

/// What a call comes to at Gmail: the labels put on each message it names, and those taken off.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Relabel {
    add: Vec<String>,
    remove: Vec<String>,
}

impl Relabel {
    fn of(change: &Change<RemoteMailboxId>, labels: &[Label]) -> Self {
        let (flags_on, flags_off) = labels::flag_labels(change.set, change.clear);
        let mut add: Vec<String> = flags_on.into_iter().map(str::to_owned).collect();
        let mut remove: Vec<String> = flags_off.into_iter().map(str::to_owned).collect();
        let ids = |mailboxes: &[RemoteMailboxId]| {
            mailboxes.iter().map(|mailbox| mailbox.as_str().to_owned()).collect::<Vec<_>>()
        };
        match &change.refile {
            None => {}
            Some(Refile::Labels { add: on, remove: off }) => {
                add.extend(ids(on));
                remove.extend(ids(off));
            }
            Some(Refile::To(targets)) => {
                add.extend(ids(targets));
                let moved_out =
                    labels::filing(labels).filter(|label| !targets.iter().any(|target| target.as_str() == *label));
                remove.extend(moved_out.map(str::to_owned));
            }
        }
        add.retain(|label| labels::is_settable(label));
        remove.retain(|label| labels::is_settable(label));
        Self { add, remove }
    }

    fn is_empty(&self) -> bool {
        self.add.is_empty() && self.remove.is_empty()
    }

    /// It without the labels `listed`, all that Gmail has now, lacks.
    fn without_gone(mut self, listed: &[Label]) -> Self {
        for labels in [&mut self.add, &mut self.remove] {
            labels.retain(|label| listed.iter().any(|there| there.id == *label));
        }
        self
    }

    /// Makes it on those of `messages` Gmail still has, `labels` being the account's.
    fn put_on(&self, api: &Api, labels: &mut Labels, messages: &[RemoteRef]) -> Result<(), ServerError> {
        let refused = match self.make(api, messages) {
            Err(refused @ ServerError::Refused(_)) => refused,
            made => return made,
        };
        // Gmail turns down a request that names a label deleted since, whatever else it asks.
        let still_there = self.clone().without_gone(labels.list()?);
        if still_there == *self || still_there.add != self.add {
            return Err(refused);
        }
        still_there.make(api, messages)
    }

    /// Makes it on those of `messages` Gmail still has, in as few requests as it takes.
    fn make(&self, api: &Api, messages: &[RemoteRef]) -> Result<(), ServerError> {
        if self.is_empty() {
            return Ok(());
        }
        messages.chunks(MOST_AT_ONCE).try_for_each(|messages| self.ask(api, messages))
    }

    /// Makes it on those of `messages` Gmail still has, in one request. A message Gmail no longer
    /// has is passed over; a request for more than one that Gmail turns down is asked again of
    /// those it still has, until it is done or turned down with each of them there.
    fn ask(&self, api: &Api, messages: &[RemoteRef]) -> Result<(), ServerError> {
        let turned_down = match messages {
            [] => return Ok(()),
            [message] => {
                let asked = json!({ "addLabelIds": self.add, "removeLabelIds": self.remove });
                return api.post(&format!("/messages/{message}/modify"), &asked, cost::MODIFY).map(drop);
            }
            _ => {
                let ids: Vec<&str> = messages.iter().map(RemoteRef::as_str).collect();
                let asked = json!({ "ids": ids, "addLabelIds": self.add, "removeLabelIds": self.remove });
                match api.post("/messages/batchModify", &asked, cost::BATCH_MODIFY) {
                    Ok(Some(_)) => return Ok(()),
                    Ok(None) => ServerError::Garbled("Gmail couldn’t find messages it has.".to_owned()),
                    Err(refused @ ServerError::Refused(_)) => refused,
                    Err(other) => return Err(other),
                }
            }
        };
        let held = messages::held(api, messages)?;
        if held.len() == messages.len() {
            return Err(turned_down);
        }
        self.ask(api, &held)
    }
}

/// Keeps `message`, a draft written here, in Gmail's drafts, in the conversation of the message it
/// answers: the name Gmail keeps it under.
pub(super) fn save_draft(api: &Api, message: &Built) -> Result<RemoteRef, ServerError> {
    #[derive(Deserialize)]
    struct Draft {
        message: Message,
    }
    let keep = |thread: Value| upload(api, "/drafts", &json!({ "message": thread }), message, cost::NEW_DRAFT);
    let answer = in_its_conversation(api, message, keep).map_err(asked_again)?;
    let draft: Draft = read(&answer)?;
    Ok(RemoteRef::new(draft.message.id))
}

/// Deletes for good those of `messages` that are drafts, in Trash or not. Gives the rest: other
/// mail, a draft sent in the meantime, and what Gmail has no more.
fn delete_drafts(api: &Api, messages: &[RemoteRef]) -> Result<Vec<RemoteRef>, ServerError> {
    let mut drafts = drafts(api, messages)?;
    let mut others = Vec::new();
    for message in messages {
        let is_deleted = match drafts.remove(message) {
            Some(draft) => api.delete(&format!("/drafts/{draft}"), cost::DELETE_DRAFT)?,
            None => false,
        };
        if !is_deleted {
            others.push(message.clone());
        }
    }
    Ok(others)
}

/// The id of the draft each of `messages` is the message of, for those that are: Gmail deletes a
/// draft by its own id, found among the drafts it lists.
fn drafts(api: &Api, messages: &[RemoteRef]) -> Result<HashMap<RemoteRef, String>, ServerError> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Drafts {
        #[serde(default)]
        drafts: Vec<Draft>,
        #[serde(default)]
        next_page_token: Option<String>,
    }
    #[derive(Deserialize)]
    struct Draft {
        id: String,
        message: Message,
    }
    let mut found = HashMap::new();
    let mut page_token: Option<String> = None;
    loop {
        let mut pairs = vec![("includeSpamTrash", "true"), ("maxResults", DRAFTS_PAGE)];
        pairs.extend(page_token.as_deref().map(|token| ("pageToken", token)));
        let page: Drafts = api
            .get(&format!("/drafts{}", query(&pairs)), cost::DRAFTS)?
            .ok_or_else(|| ServerError::Garbled("Gmail has no list of drafts.".to_owned()))?;
        let named = page.drafts.into_iter().map(|draft| (RemoteRef::new(draft.message.id), draft.id));
        found.extend(named.filter(|(message, _)| messages.contains(message)));
        match page.next_page_token {
            Some(token) if found.len() < messages.len() => page_token = Some(token),
            _ => return Ok(found),
        }
    }
}

/// Has Gmail send `message` to its envelope's recipients, those its To and Cc don't name as Bcc,
/// in the conversation of the message it answers: the name Gmail keeps its copy under.
pub(super) fn send(api: &Api, message: &Built) -> Result<Option<RemoteRef>, SendError> {
    let copy = message.senders_copy();
    let send = |thread: Value| upload(api, "/messages/send", &thread, &copy, cost::SEND);
    let answer = in_its_conversation(api, message, send)?;
    // It went, whatever the answer reads as: one that can't be read only leaves the copy unnamed.
    let kept: Option<Message> = read(&answer).ok();
    Ok(kept.map(|kept| RemoteRef::new(kept.id)))
}

/// What `hand_over` comes to, told how Gmail names the conversation `message` joins. Turned down with
/// one, it is asked again with none: the conversation may be gone since it was found, and Gmail
/// says so as of anything else wrong. What Gmail turned down it didn't do.
fn in_its_conversation(
    api: &Api,
    message: &Built,
    hand_over: impl Fn(Value) -> Result<Vec<u8>, SendError>,
) -> Result<Vec<u8>, SendError> {
    if let Some(thread) = thread_of(api, message).map_err(SendError::TurnedBack)? {
        match hand_over(json!({ "threadId": thread })) {
            Err(SendError::TurnedBack(ServerError::Refused(_))) => {}
            answered => return answered,
        }
    }
    hand_over(json!({}))
}

/// The conversation of the message `message` answers, found by the Message-ID its In-Reply-To names,
/// else the last its References do; or, where Gmail doesn't have that message, of the newest it has
/// of the others its References name.
fn thread_of(api: &Api, message: &Built) -> Result<Option<String>, ServerError> {
    let summary = HeaderSummary::of_message(&message.header());
    let Some(answered) = summary.in_reply_to.or_else(|| summary.references.last().cloned()) else {
        return Ok(None);
    };
    if let Some(thread) = conversation_of(api, slice::from_ref(&answered))? {
        return Ok(Some(thread));
    }
    let earlier: Vec<String> =
        summary.references.into_iter().rev().filter(|id| *id != answered).take(EARLIER).collect();
    if earlier.is_empty() { Ok(None) } else { conversation_of(api, &earlier) }
}

/// The conversation of the newest message Gmail has of those whose Message-IDs are `ids`.
fn conversation_of(api: &Api, ids: &[String]) -> Result<Option<String>, ServerError> {
    let Some(search) = message_ids(ids) else { return Ok(None) };
    let listing = messages::list(api, &[("q", &search), ("includeSpamTrash", "true"), ("maxResults", "1")])?;
    Ok(listing.messages.into_iter().find_map(|message| message.thread_id))
}

#[cfg(test)]
mod tests;
