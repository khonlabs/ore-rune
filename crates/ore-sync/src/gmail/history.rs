//! Gmail's history of an account: a record of each change, numbered, kept for a week or more. Its
//! records since Ore last read them, taken in order, come to what is to be listed, what changed and
//! what is gone ([`Fold`]). A record promises which labels were put on a message or taken off it,
//! never which others it carries; and some name a message without a word of what happened to it,
//! which is then read whole.
//!
//! The number Gmail gives for the whole history may be ahead of the records it shows: for a few
//! seconds now and then it counts mail that no record brings yet. So the history is read as far as
//! its last record shown, and never as far as that number.

use std::collections::{BTreeMap, HashMap, HashSet};

use ore_core::{Change, RemoteMailboxId, RemoteRef, ServerError, SyncState};
use serde::Deserialize;

use super::api::{Api, cost, query};
use super::categories;
use super::cursor::Failing;
use super::labels::{self, DRAFT, Places, SPAM, STARRED, TRASH};

/// How many messages one read of the history lists at most.
pub(super) const BATCH: usize = 50;
/// How many history records one read takes at most: the most Gmail gives at once.
const HISTORY_PAGE: usize = 500;

/// The number of the newest change in the account's history, whose record may not show yet.
pub(super) fn history_now(api: &Api) -> Result<u64, ServerError> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Profile {
        history_id: String,
    }
    let path = format!("/profile{}", query(&[("fields", "historyId")]));
    let profile: Profile =
        api.get(&path, cost::PROFILE)?.ok_or_else(|| ServerError::Garbled("Gmail has no profile.".to_owned()))?;
    number(&profile.history_id)
}

/// Every record the history shows since `start`; none when Gmail no longer keeps it from there.
pub(super) fn history_since(api: &Api, start: u64) -> Result<Option<Vec<Record>>, ServerError> {
    let Some(first) = history_page(api, start, None)? else { return Ok(None) };
    let mut records = first.history;
    let mut next = first.next_page_token;
    // A page may hold nothing, and name the next all the same.
    while let Some(token) = next {
        let Some(page) = history_page(api, start, Some(&token))? else { return Ok(None) };
        records.extend(page.history);
        next = page.next_page_token;
    }
    Ok(Some(records))
}

/// The page of the history since `start` that `token` names, the first for none; none when Gmail no
/// longer keeps the history from there. It says so with a 404, “typically”: one it turns down as asking
/// for no history of its own comes to the same, or the account would never be read again.
fn history_page(api: &Api, start: u64, token: Option<&str>) -> Result<Option<History>, ServerError> {
    let (start, size) = (start.to_string(), HISTORY_PAGE.to_string());
    let mut pairs = vec![("startHistoryId", start.as_str()), ("maxResults", size.as_str()), ("fields", HISTORY_FIELDS)];
    pairs.extend(token.map(|token| ("pageToken", token)));
    match api.get(&format!("/history{}", query(&pairs)), cost::HISTORY) {
        Err(ServerError::Refused(_)) => Ok(None),
        page => page,
    }
}

/// What a request for the history asks Gmail for of it (its `fields`): what it promises of each
/// record, what [`History`] reads, and the number of the whole. That one is asked for and never
/// read: it alone is in every answer, and one with none of the fields asked for, as each would be
/// while nothing happens in the account, isn't JSON Ore can read.
const HISTORY_FIELDS: &str = "historyId,nextPageToken,history(id,messages/id,messagesAdded/message/id,\
                              messagesDeleted/message/id,labelsAdded(message/id,labelIds),\
                              labelsRemoved(message/id,labelIds))";

/// A page of the account's history.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct History {
    #[serde(default)]
    history: Vec<Record>,
    #[serde(default)]
    next_page_token: Option<String>,
}

/// One change Gmail recorded.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Record {
    id: String,
    /// Every message it touched, those below among them.
    #[serde(default)]
    messages: Vec<Named>,
    #[serde(default)]
    messages_added: Vec<Touched>,
    #[serde(default)]
    messages_deleted: Vec<Touched>,
    #[serde(default)]
    labels_added: Vec<Relabeled>,
    #[serde(default)]
    labels_removed: Vec<Relabeled>,
}

impl Record {
    /// Every label it says was put on a message or taken off one.
    pub fn labels(&self) -> impl Iterator<Item = &String> {
        self.labels_added.iter().chain(&self.labels_removed).flat_map(|changed| &changed.label_ids)
    }

    /// The messages it says no more of than that something happened to them.
    fn untold(&self) -> impl Iterator<Item = &String> {
        let moved = self.messages_added.iter().chain(&self.messages_deleted).map(|touched| &touched.message.id);
        let relabeled = self.labels_added.iter().chain(&self.labels_removed).map(|changed| &changed.message.id);
        let told: HashSet<&String> = moved.chain(relabeled).collect();
        self.messages.iter().map(|named| &named.id).filter(move |id| !told.contains(id))
    }
}

/// A message a record touched. Gmail promises its names alone: what else it is now, or was then, it
/// may leave out.
#[derive(Deserialize)]
struct Touched {
    message: Named,
}

#[derive(Deserialize)]
struct Named {
    id: String,
}

/// A message labels were put on or taken off: those labels.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Relabeled {
    message: Named,
    #[serde(default)]
    label_ids: Vec<String>,
}

impl Relabeled {
    fn names(&self, label: &str) -> bool {
        self.label_ids.iter().any(|named| named == label)
    }
}

/// Records of the history taken in order, as what they come to for an account Ore holds as `state`
/// says: messages that came, messages to list, the labels put on messages Ore holds and taken off
/// them, and messages gone.
pub(super) struct Fold<'s> {
    state: &'s SyncState,
    /// The messages Gmail failed to describe before, asked for apart.
    failing: &'s [Failing],
    /// The number of the last record taken.
    last: Option<u64>,
    /// The messages that came, by their ids, in the order they did.
    came: Vec<String>,
    /// Messages to list, read whole as they are now, by their ids: each with where it stands among
    /// them.
    list: HashMap<String, Turn>,
    /// For each message Ore holds, by its id, each label that was put on it or taken off, and
    /// whether that left it on.
    relabeled: BTreeMap<String, BTreeMap<String, bool>>,
    deleted: HashSet<String>,
}

/// Where a message stands among those to list: by the number of the record that brought it, then
/// by how many were brought before it.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Turn {
    record: u64,
    after: usize,
}

/// The messages listed in one change set.
pub(super) struct Batch {
    pub ids: Vec<String>,
    /// How far the history is then read, when more is to be listed.
    pub cut_at: Option<u64>,
}

impl<'s> Fold<'s> {
    pub fn new(state: &'s SyncState, failing: &'s [Failing]) -> Self {
        Self {
            state,
            failing,
            last: None,
            came: Vec::new(),
            list: HashMap::new(),
            relabeled: BTreeMap::new(),
            deleted: HashSet::new(),
        }
    }

    pub fn take(&mut self, record: &Record, places: &Places) -> Result<(), ServerError> {
        let number = number(&record.id)?;
        self.last = self.last.max(Some(number));
        for added in &record.messages_added {
            let id = &added.message.id;
            self.deleted.remove(id);
            self.came.push(id.clone());
            // One Ore holds came by its conversation or a search: what changed of it since follows.
            if self.state.wants(&RemoteRef::new(id.as_str())) {
                self.list(id, number);
            }
        }
        for deleted in &record.messages_deleted {
            self.delete(&deleted.message.id);
        }
        for changed in &record.labels_added {
            self.relabel(changed, true, number, places);
        }
        for changed in &record.labels_removed {
            self.relabel(changed, false, number, places);
        }
        for id in record.untold() {
            if !self.deleted.contains(id) {
                self.list(id, number);
            }
        }
        Ok(())
    }

    /// The number of the last record taken: how far the history is read once all of it is listed.
    pub fn last(&self) -> Option<u64> {
        self.last
    }

    /// Message `id` is gone, as a record says, or as Gmail hasn't it when asked: nothing else that
    /// happened to it counts.
    pub fn delete(&mut self, id: &str) {
        self.came.retain(|came| came != id);
        self.list.remove(id);
        self.relabeled.remove(id);
        self.deleted.insert(id.to_owned());
    }

    /// `changed`, by the record numbered `record`, had its labels put `on`, or taken off. That is
    /// kept for a message Ore holds, or has it listed where the labels alone don't say what it is
    /// now; one Ore lacks is listed when it belongs somewhere Ore shows it from now on.
    fn relabel(&mut self, changed: &Relabeled, on: bool, record: u64, places: &Places) {
        let id = &changed.message.id;
        if self.deleted.contains(id) {
            return;
        }
        let reference = RemoteRef::new(id.as_str());
        let listed = if self.state.known.contains(&reference) {
            let labels = self.relabeled.entry(id.clone()).or_default();
            labels.extend(changed.label_ids.iter().map(|label| (label.clone(), on)));
            // Which category it is in follows from every label it carries, not from the one that
            // changed; and a draft no more is a message sent, which says otherwise.
            changed.label_ids.iter().any(|label| categories::sorts(label)) || (!on && changed.names(DRAFT))
        } else if self.state.let_go.contains(&reference) {
            // Deleted for good here, and taken out of the Trash elsewhere.
            !on && changed.names(TRASH)
        } else if on {
            // Moved to the Inbox, labelled, or starred: Flagged shows it, however old it is.
            changed.names(STARRED) || !places.filed(&changed.label_ids).is_empty()
        } else {
            // Out of Spam or Trash, it is back among the rest.
            changed.names(SPAM) || changed.names(TRASH)
        };
        if listed {
            self.list(id, record);
        }
    }

    /// Has message `id`, which the record numbered `record` brought, listed: in its turn, if it is
    /// to be already. One Gmail failed on before is asked for apart from these.
    fn list(&mut self, id: &str, record: u64) {
        if self.failing.iter().any(|failing| failing.id == id) {
            return;
        }
        let after = self.list.len();
        self.list.entry(id.to_owned()).or_insert(Turn { record, after });
    }

    /// The messages to list next, the history having been read from `start`. Those that came are
    /// first, the newest before the rest: what else changed, be it thousands of messages archived,
    /// never keeps new mail waiting. While more came than one batch lists, the history isn't read
    /// past, and the next read finds those left. Then come the others the first records brought, up
    /// to the one that fills the batch, with all that one did.
    pub fn batch(&self, start: u64) -> Batch {
        let came: HashSet<&String> = self.came.iter().collect();
        let (mut arrivals, mut others): (Vec<_>, Vec<_>) =
            self.list.iter().map(|(id, turn)| (*turn, id)).partition(|(_, id)| came.contains(id));
        arrivals.sort_unstable_by(|a, b| b.cmp(a));
        others.sort_unstable();
        let room = BATCH.saturating_sub(arrivals.len());
        let filled = match room.checked_sub(1) {
            Some(last) => others.get(last).map(|(turn, _)| turn.record),
            None => Some(start),
        };
        let cut_at = match arrivals.len() > BATCH {
            true => Some(start),
            false => filled.filter(|filled| others.last().is_some_and(|(turn, _)| turn.record > *filled)),
        };
        let others = others.into_iter().take_while(|(turn, _)| cut_at.is_none_or(|cut_at| turn.record <= cut_at));
        let taken = arrivals.into_iter().take(BATCH).chain(others);
        Batch { ids: taken.map(|(_, id)| id.clone()).collect(), cut_at }
    }

    /// What the messages Ore holds changed by.
    pub fn changes(&self, places: &Places) -> Vec<(RemoteRef, Change<RemoteMailboxId>)> {
        let changes = self.relabeled.iter().map(|(id, labels)| {
            let left = |on: bool| -> Vec<String> {
                labels.iter().filter(|&(_, &is_on)| is_on == on).map(|(label, _)| label.clone()).collect()
            };
            (RemoteRef::new(id.as_str()), labels::change(&left(true), &left(false), places))
        });
        changes.filter(|(_, change)| !change.is_empty()).collect()
    }

    /// The messages that came and are there still, in the order they came.
    pub fn came(&self) -> impl Iterator<Item = &String> + use<'_, 's> {
        self.came.iter()
    }

    /// Whether message `id` came, and is there still.
    pub fn has_come(&self, id: &str) -> bool {
        self.came.iter().any(|came| came == id)
    }

    /// Whether message `id` is gone.
    pub fn is_gone(&self, id: &str) -> bool {
        self.deleted.contains(id)
    }

    /// The messages gone that Ore held, or remembers as deleted for good here.
    pub fn gone(&self) -> impl Iterator<Item = RemoteRef> {
        let gone = self.deleted.iter().map(|id| RemoteRef::new(id.as_str()));
        gone.filter(|reference| !self.state.lacks(reference))
    }
}

/// A number Gmail writes as a string.
fn number(written: &str) -> Result<u64, ServerError> {
    written.parse().map_err(|_| ServerError::Garbled(format!("Gmail wrote “{written}” for a number.")))
}
