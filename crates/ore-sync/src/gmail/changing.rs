//! Changing Gmail: a message's flags and labels, Trash, drafts, and mail sent.
//!
//! Each change is said with labels: Unread and Starred are flags, the rest file a message. A call
//! puts the same labels on each message it names and takes the same ones off, a batch of messages
//! at a time; Gmail alone files messages in Sent and Drafts, so those are left out. A message is
//! put in Trash, and taken out, by Gmail's own requests for it. Gmail runs a batch's requests in
//! any order, so a call goes in steps, one batch after another: out of Trash first, labels next,
//! into Trash last. Doing any of it twice does no more than once, and a message Gmail no longer
//! has is passed over. Deleting for good puts a message in Trash, which Gmail empties after 30
//! days: Ore isn't let delete mail itself (see [`SCOPES`](super::SCOPES)).
//!
//! A draft is kept in Gmail's own drafts, and the copy it replaces deleted. A reply, drafted or
//! sent, joins the conversation of the message it answers, which Gmail finds by its Message-ID.
//! Gmail files what it sends in Sent itself, Bcc recipients named.

use ore_core::{Call, DraftSave, Refile, RemoteMailboxId, RemoteRef, ServerError, Work};
use ore_mime::builder::{Built, adding_bcc};
use ore_mime::message::HeaderSummary;
use serde::Deserialize;
use serde_json::json;

use super::api::{Api, MAILBOX, asked_again, cost, query, read};
use super::batch::Item;
use super::labels::{self, Label, TRASH};
use super::messages::{self, Message};
use crate::SendError;

/// How many drafts one page of them lists: the most Gmail lists at once.
const DRAFTS_PAGE: &str = "500";

/// Does what `call` asks of each message it names. `labels` are those Gmail lists for the
/// account: a message moved is taken out of every one of them it isn't moved to.
pub(super) fn perform(api: &Api, labels: &[Label], call: &Call) -> Result<(), ServerError> {
    let steps = Steps::of(&call.work, labels);
    let each = |item: &dyn Fn(&RemoteRef) -> Item| call.references.iter().map(item).collect::<Vec<Item>>();
    if steps.untrash {
        api.batch(&each(&|message| Item::post_empty(format!("{MAILBOX}/messages/{message}/untrash"), cost::UNTRASH)))?;
    }
    if !steps.add.is_empty() || !steps.remove.is_empty() {
        let json = json!({ "addLabelIds": steps.add, "removeLabelIds": steps.remove }).to_string().into_bytes();
        api.batch(&each(&|message| {
            Item::post(format!("{MAILBOX}/messages/{message}/modify"), json.clone(), cost::MODIFY)
        }))?;
    }
    if steps.trash {
        api.batch(&each(&|message| Item::post_empty(format!("{MAILBOX}/messages/{message}/trash"), cost::TRASH)))?;
    }
    Ok(())
}

/// What a call comes to at Gmail, in the order it is done: out of Trash, the labels put on and
/// taken off, into Trash.
#[derive(Debug, Default, PartialEq, Eq)]
struct Steps {
    untrash: bool,
    add: Vec<String>,
    remove: Vec<String>,
    trash: bool,
}

impl Steps {
    fn of(work: &Work, labels: &[Label]) -> Self {
        let change = match work {
            Work::DeleteForever => return Self { trash: true, ..Self::default() },
            Work::Change(change) => change,
        };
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
        let trash = take(&mut add, TRASH);
        let untrash = take(&mut remove, TRASH);
        Self { untrash, add, remove, trash }
    }
}

/// Whether `labels` held `label`, taken out of them.
fn take(labels: &mut Vec<String>, label: &str) -> bool {
    let held = labels.len();
    labels.retain(|other| other != label);
    labels.len() != held
}

/// Keeps `source`, the draft `save` uploads, in Gmail's drafts, then deletes the copy it replaces:
/// the name Gmail keeps the new copy under.
pub(super) fn save_draft(api: &Api, save: &DraftSave, source: &[u8]) -> Result<RemoteRef, ServerError> {
    #[derive(Deserialize)]
    struct Draft {
        message: Message,
    }
    let message = thread_of(api, source)?.map_or_else(|| json!({}), |thread| json!({ "threadId": thread }));
    let answer = api.upload("/drafts", &json!({ "message": message }), source, cost::NEW_DRAFT).map_err(asked_again)?;
    let draft: Draft = read(&answer)?;
    if let Some(replaced) = &save.replacing {
        delete_draft(api, replaced)?;
    }
    Ok(RemoteRef::new(draft.message.id))
}

/// Deletes the draft whose message Gmail calls `message`, unless Gmail no longer has it. Gmail
/// deletes a draft by its own id, found among the drafts it lists.
fn delete_draft(api: &Api, message: &RemoteRef) -> Result<(), ServerError> {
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
    let mut page_token: Option<String> = None;
    loop {
        let mut pairs = vec![("maxResults", DRAFTS_PAGE)];
        pairs.extend(page_token.as_deref().map(|token| ("pageToken", token)));
        let page: Drafts = api
            .get(&format!("/drafts{}", query(&pairs)), cost::DRAFTS)?
            .ok_or_else(|| ServerError::Garbled("Gmail has no list of drafts.".to_owned()))?;
        if let Some(draft) = page.drafts.iter().find(|draft| draft.message.id == message.as_str()) {
            api.delete(&format!("/drafts/{}", draft.id), cost::DELETE_DRAFT)?;
            return Ok(());
        }
        match page.next_page_token {
            Some(token) => page_token = Some(token),
            None => return Ok(()),
        }
    }
}

/// Has Gmail send `message` to its envelope's recipients, those its To and Cc don't name as Bcc,
/// in the conversation of the message it answers.
pub(super) fn send(api: &Api, message: &Built) -> Result<(), SendError> {
    let source = adding_bcc(&message.bytes, &message.envelope);
    let thread = thread_of(api, &source).map_err(SendError::TurnedBack)?;
    let metadata = thread.map_or_else(|| json!({}), |thread| json!({ "threadId": thread }));
    api.upload("/messages/send", &metadata, &source, cost::SEND)?;
    Ok(())
}

/// The conversation of the message `source` answers, when Gmail has that message: found by the
/// Message-ID its In-Reply-To names, else the last its References do.
fn thread_of(api: &Api, source: &[u8]) -> Result<Option<String>, ServerError> {
    let summary = HeaderSummary::of_message(source);
    let Some(answered) = summary.in_reply_to.or_else(|| summary.references.last().cloned()) else {
        return Ok(None);
    };
    let search = format!("rfc822msgid:{answered}");
    let listing = messages::list(api, &[("q", &search), ("includeSpamTrash", "true"), ("maxResults", "1")])?;
    Ok(listing.messages.into_iter().find_map(|message| message.thread_id))
}

#[cfg(test)]
mod tests;
