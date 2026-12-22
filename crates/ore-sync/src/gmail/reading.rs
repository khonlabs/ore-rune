//! Reading Gmail: what changed in the account since Ore last read it, older mail, messages read
//! again, and a message whole.
//!
//! Gmail is read as one scope, the whole account, Spam and Trash included. Gmail numbers each
//! change it keeps a history of, and the cursor holds the number Ore has read the history up to. A
//! first read takes that number before it lists anything, so whatever changes while it lists is
//! read after; it then lists the newest messages, a batch at a time, up to [`FIRST_READ`]. Each
//! read after takes the whole history since: messages that came are listed, a batch at a time,
//! messages deleted vanish, and those whose labels changed change by those labels alone: a record
//! promises which they were, never which others the message carries. A history Gmail no longer keeps
//! (it keeps about a week of it) resets the scope, read anew.
//!
//! Older mail is read back a batch at a time by listing what came before the oldest message read
//! so far, which the cursor also holds. A message is listed from what Gmail says of it without its
//! bodies ([`messages`](super::messages)), many at a time in batches.

use std::collections::{BTreeMap, HashMap, HashSet};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ore_core::{
    Change, ChangeSet, Header, Reading, RemoteMailboxId, RemoteRef, ServerError, SyncCursor, SyncScope, SyncState,
};
use serde::Deserialize;

use super::api::{Api, cost, query};
use super::categories;
use super::labels::{self, Labels, Places, SPAM, TRASH};
use super::messages;

/// How many of the account's newest messages a first read lists: a list's worth several times
/// over. Older ones are read back when asked for.
const FIRST_READ: usize = 200;
/// How many messages one change set lists at most.
const BATCH: usize = 50;
/// How many ids one listing asks for: room to pass over those Ore holds without asking again.
const LISTING: usize = 100;
/// How many history records one read takes at most: the most Gmail gives at once.
const HISTORY_PAGE: usize = 500;
/// What a cursor this session writes starts with.
const VERSION: &str = "gmail2";
/// What one starts with from before Ore read Gmail's categories.
const UNSORTED: &str = "gmail1";

/// How far Ore has read the account.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Cursor {
    /// The history read up to.
    pub history: u64,
    /// When the oldest message read came, in milliseconds since 1970: where reading back goes on
    /// from. None while none has been read.
    pub back: Option<i64>,
    /// How many more messages the first read lists before the history is read.
    pub first_left: usize,
    /// Whether the mail read so far is in the categories Gmail has it in. Not under a cursor from
    /// before Ore read them: the next sync asks for them.
    pub sorted: bool,
}

impl Cursor {
    /// The cursor `cursor` writes, when this session wrote it.
    pub fn of(cursor: &SyncCursor) -> Option<Self> {
        let mut fields = cursor.as_str().split(':');
        let sorted = match fields.next()? {
            VERSION => true,
            UNSORTED => false,
            _ => return None,
        };
        let history = fields.next()?.parse().ok()?;
        let back = match fields.next()? {
            "-" => None,
            millis => Some(millis.parse().ok()?),
        };
        let first_left = fields.next()?.parse().ok()?;
        fields.next().is_none().then_some(Self { history, back, first_left, sorted })
    }

    pub fn write(&self) -> SyncCursor {
        let back = self.back.map_or_else(|| "-".to_owned(), |millis| millis.to_string());
        let version = if self.sorted { VERSION } else { UNSORTED };
        SyncCursor::new(format!("{version}:{}:{back}:{}", self.history, self.first_left))
    }
}

/// What changed in the account since `state`, as one change set: see the module's description.
pub(super) fn sync(api: &Api, labels: &mut Labels, state: &SyncState) -> Result<ChangeSet, ServerError> {
    let mut changes = ChangeSet::new(SyncScope::Account);
    let cursor = match state.progress.cursor.as_ref().map(Cursor::of) {
        None => return first_read(api, labels, &state.known, changes),
        // Read before in words this session doesn't write: the account is read anew.
        Some(None) => return reset(api, labels, changes),
        Some(Some(cursor)) => cursor,
    };
    if !cursor.sorted {
        // Asked for before the history is, which says what Gmail sorts again from here on.
        changes.categories = categories::sorted(api, &state.known)?;
    }
    let cursor = Cursor { sorted: true, ..cursor };
    if cursor.first_left > 0 {
        read_on_first(api, labels, &state.known, cursor, changes)
    } else {
        history(api, labels, state, cursor, changes)
    }
}

/// The newest batch of the account's mail older than the oldest `state` read it back to. Under a
/// cursor this session doesn't write, nothing: the next sync reads the account anew.
pub(super) fn older(api: &Api, labels: &mut Labels, state: &SyncState) -> Result<ChangeSet, ServerError> {
    let mut changes = ChangeSet::older(SyncScope::Account);
    let Some(cursor) = state.progress.cursor.as_ref().and_then(Cursor::of) else { return Ok(changes) };
    let Some(back) = cursor.back else {
        // Nothing has been read yet: the account had nothing to read.
        changes.reached_end = true;
        return Ok(changes);
    };
    let step = read_back(api, labels, &state.known, Some(back), BATCH)?;
    changes.reached_end = step.reached_end;
    changes.cursor = Some(Cursor { back: step.back.or(cursor.back), ..cursor }.write());
    changes.upserts = step.headers;
    Ok(changes)
}

/// The messages Gmail calls by `references`, read again: each it has as an upsert, each it hasn't
/// as vanished.
pub(super) fn refetch(api: &Api, labels: &mut Labels, references: &[RemoteRef]) -> Result<ChangeSet, ServerError> {
    let ids: Vec<String> = references.iter().map(|reference| reference.as_str().to_owned()).collect();
    let (headers, missing) = fetch(api, labels, &ids)?;
    let mut changes = ChangeSet::new(SyncScope::Account);
    changes.upserts = headers;
    changes.vanished = missing.into_iter().map(RemoteRef::new).collect();
    Ok(changes)
}

/// The whole of message `reference`, as its RFC 5322 source.
pub(super) fn source(api: &Api, reference: &RemoteRef) -> Result<Vec<u8>, ServerError> {
    #[derive(Deserialize)]
    struct Raw {
        raw: String,
    }
    let path = format!("/messages/{}{}", reference, query(&[("format", "raw"), ("fields", "raw")]));
    let raw: Raw = api
        .get(&path, cost::MESSAGE)?
        .ok_or_else(|| ServerError::Refused("Gmail no longer has that message.".to_owned()))?;
    // Base64 for addresses, padded or not.
    URL_SAFE_NO_PAD
        .decode(raw.raw.trim_end_matches('='))
        .map_err(|_| ServerError::Garbled("Gmail sent a message Ore couldn’t read.".to_owned()))
}

/// The headers of the messages `ids` names that Gmail has, and the ids of those it hasn't.
fn fetch(api: &Api, labels: &mut Labels, ids: &[String]) -> Result<(Vec<Header>, Vec<String>), ServerError> {
    let (found, missing) = messages::fetch(api, ids)?;
    Ok((messages::headers(&found, labels)?, missing))
}

/// The account read anew: what it held is forgotten, and its newest mail read again.
fn reset(api: &Api, labels: &mut Labels, mut changes: ChangeSet) -> Result<ChangeSet, ServerError> {
    changes.reset = true;
    first_read(api, labels, &HashSet::new(), changes)
}

/// The first read's first batch, from the history's number now.
fn first_read(
    api: &Api,
    labels: &mut Labels,
    known: &HashSet<RemoteRef>,
    changes: ChangeSet,
) -> Result<ChangeSet, ServerError> {
    let cursor = Cursor { history: history_now(api)?, back: None, first_left: FIRST_READ, sorted: true };
    read_on_first(api, labels, known, cursor, changes)
}

/// The number of the newest change in the account's history.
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

/// The first read's next batch, back from where `cursor` left it.
fn read_on_first(
    api: &Api,
    labels: &mut Labels,
    known: &HashSet<RemoteRef>,
    cursor: Cursor,
    mut changes: ChangeSet,
) -> Result<ChangeSet, ServerError> {
    let step = read_back(api, labels, known, cursor.back, BATCH.min(cursor.first_left))?;
    let first_left = if step.reached_end { 0 } else { cursor.first_left.saturating_sub(step.listed) };
    changes.reached_end = step.reached_end;
    changes.reading = Reading::On { more: first_left > 0 };
    changes.cursor = Some(Cursor { back: step.back.or(cursor.back), first_left, ..cursor }.write());
    changes.upserts = step.headers;
    Ok(changes)
}

/// What one step back in time read.
struct Step {
    headers: Vec<Header>,
    /// How many messages it listed that Ore lacked, those gone since included.
    listed: usize,
    /// When the oldest of them came; none when it read none.
    back: Option<i64>,
    /// It listed the account's oldest message.
    reached_end: bool,
}

/// The newest `wanted` of the account's messages that came before `back` (all of them, for none)
/// and that `known` lacks.
fn read_back(
    api: &Api,
    labels: &mut Labels,
    known: &HashSet<RemoteRef>,
    back: Option<i64>,
    wanted: usize,
) -> Result<Step, ServerError> {
    // Gmail's dates are in whole seconds: mail in the oldest second read is listed again, and
    // what of it Ore holds passed over.
    let before = back.map(|millis| format!("before:{}", millis.div_euclid(1000) + 1));
    let size = LISTING.to_string();
    let mut ids: Vec<String> = Vec::new();
    let mut page_token: Option<String> = None;
    let reached_end = loop {
        let mut pairs = vec![("includeSpamTrash", "true"), ("maxResults", size.as_str())];
        pairs.extend(before.as_deref().map(|before| ("q", before)));
        pairs.extend(page_token.as_deref().map(|token| ("pageToken", token)));
        let listing = messages::list(api, &pairs)?;
        let unheld: Vec<String> = listing
            .messages
            .into_iter()
            .map(|listed| listed.id)
            .filter(|id| !known.contains(&RemoteRef::new(id.as_str())))
            .collect();
        let room = wanted.saturating_sub(ids.len());
        let left_over = unheld.len() > room;
        ids.extend(unheld.into_iter().take(room));
        if ids.len() >= wanted || listing.next_page_token.is_none() {
            // The oldest message is listed once the last page is, all of it.
            break listing.next_page_token.is_none() && !left_over;
        }
        page_token = listing.next_page_token;
    };
    let (headers, _) = fetch(api, labels, &ids)?;
    let back = headers.iter().map(|header| header.received.as_millisecond()).min();
    Ok(Step { listed: ids.len(), headers, back, reached_end })
}

/// The history since `cursor`, all of it, folded into one change set, which lists a batch of the
/// messages it brings. When it brings more, the cursor goes no further than the record the batch
/// ends with, and the next read takes all that follows again: what changed twice changes a message
/// here to where it ended up, never to what it passed through on the way.
fn history(
    api: &Api,
    labels: &mut Labels,
    state: &SyncState,
    cursor: Cursor,
    mut changes: ChangeSet,
) -> Result<ChangeSet, ServerError> {
    let Some((records, now)) = history_since(api, cursor.history)? else {
        // Gmail no longer keeps the history from there.
        return reset(api, labels, changes);
    };
    let places = labels.placing(records.iter().flat_map(Record::labels))?;
    let mut fold = Fold::default();
    for record in &records {
        fold.take(record, &state.known, places)?;
    }
    let batch = fold.batch();
    changes.changed = fold.changes(places, &batch.ids);
    let (headers, missing) = fetch(api, labels, &batch.ids)?;
    let known = |id: &String| state.known.contains(&RemoteRef::new(id.as_str()));
    // What is read whole is sorted as it is now, later than any category asked for before.
    changes.categories.retain(|(message, _)| !headers.iter().any(|header| header.reference == *message));
    changes.upserts = headers;
    changes.vanished =
        fold.deleted.iter().chain(&missing).filter(|id| known(id)).map(|id| RemoteRef::new(id.as_str())).collect();
    changes.reading = Reading::On { more: batch.cut_at.is_some() };
    changes.cursor = Some(Cursor { history: batch.cut_at.unwrap_or(now), ..cursor }.write());
    Ok(changes)
}

/// Every record of the history since `start`, and the history's number as the first of them were
/// read; none when Gmail no longer keeps the history from there.
fn history_since(api: &Api, start: u64) -> Result<Option<(Vec<Record>, u64)>, ServerError> {
    let Some(first) = history_page(api, start, None)? else { return Ok(None) };
    let now = number(&first.history_id)?;
    let mut records = first.history;
    let mut next = first.next_page_token;
    // A page may hold nothing, and name the next all the same.
    while let Some(token) = next {
        let Some(page) = history_page(api, start, Some(&token))? else { return Ok(None) };
        records.extend(page.history);
        next = page.next_page_token;
    }
    Ok(Some((records, now)))
}

/// The page of the history since `start` that `token` names, the first for none; none when Gmail no
/// longer keeps the history from there.
fn history_page(api: &Api, start: u64, token: Option<&str>) -> Result<Option<History>, ServerError> {
    let (start, size) = (start.to_string(), HISTORY_PAGE.to_string());
    let mut pairs = vec![("startHistoryId", start.as_str()), ("maxResults", size.as_str()), ("fields", HISTORY_FIELDS)];
    pairs.extend(token.map(|token| ("pageToken", token)));
    api.get(&format!("/history{}", query(&pairs)), cost::HISTORY)
}

/// What a request for the history asks Gmail for of it (its `fields`): what it promises of each
/// record, and what [`History`] reads.
const HISTORY_FIELDS: &str = "historyId,nextPageToken,history(id,messagesAdded/message/id,messagesDeleted/message/id,\
                              labelsAdded(message/id,labelIds),labelsRemoved(message/id,labelIds))";

/// A page of the account's history.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct History {
    #[serde(default)]
    history: Vec<Record>,
    /// The history's number now.
    history_id: String,
    #[serde(default)]
    next_page_token: Option<String>,
}

/// One change Gmail recorded.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    id: String,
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
    fn labels(&self) -> impl Iterator<Item = &String> {
        self.labels_added.iter().chain(&self.labels_removed).flat_map(|changed| &changed.label_ids)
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

/// Records of the history taken in order, as what they come to: messages to list, the labels put
/// on messages Ore holds and taken off them, and messages gone.
#[derive(Default)]
struct Fold {
    /// Messages to list, read whole as they are now, by their ids: each with where it stands among
    /// them.
    fetch: HashMap<String, Turn>,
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
struct Batch {
    ids: Vec<String>,
    /// The record that brought the last of them, when later ones brought more.
    cut_at: Option<u64>,
}

impl Fold {
    fn take(&mut self, record: &Record, known: &HashSet<RemoteRef>, places: &Places) -> Result<(), ServerError> {
        let number = number(&record.id)?;
        for added in &record.messages_added {
            self.deleted.remove(&added.message.id);
            self.list(&added.message.id, number);
        }
        for deleted in &record.messages_deleted {
            let id = &deleted.message.id;
            self.fetch.remove(id);
            self.relabeled.remove(id);
            self.deleted.insert(id.clone());
        }
        for changed in &record.labels_added {
            // A message Ore lacks that was filed anew (moved to the Inbox, labelled) is listed.
            let filed_anew = !places.filed(&changed.label_ids).is_empty();
            self.relabel(changed, true, known, filed_anew.then_some(number));
        }
        for changed in &record.labels_removed {
            // A message Ore lacks taken out of Spam or Trash is back among the rest, and listed.
            let restored = changed.label_ids.iter().any(|label| label == SPAM || label == TRASH);
            self.relabel(changed, false, known, restored.then_some(number));
        }
        // One Gmail sorted again is listed again: which category it is in follows from every label
        // it carries, not from the one that changed.
        for changed in record.labels_added.iter().chain(&record.labels_removed) {
            let id = &changed.message.id;
            let sorted = changed.label_ids.iter().any(|label| categories::sorts(label));
            if sorted && known.contains(&RemoteRef::new(id.as_str())) && !self.deleted.contains(id) {
                self.list(id, number);
            }
        }
        Ok(())
    }

    /// `changed` had its labels put `on`, or taken off: kept for a message Ore holds, and listed
    /// for one it lacks, when a record brings it so (`brought`).
    fn relabel(&mut self, changed: &Relabeled, on: bool, known: &HashSet<RemoteRef>, brought: Option<u64>) {
        let id = &changed.message.id;
        if self.deleted.contains(id) {
            return;
        }
        if known.contains(&RemoteRef::new(id.as_str())) {
            let labels = self.relabeled.entry(id.clone()).or_default();
            labels.extend(changed.label_ids.iter().map(|label| (label.clone(), on)));
        } else if let Some(record) = brought {
            self.list(id, record);
        }
    }

    /// Has message `id`, which the record numbered `record` brought, listed: in its turn, if it is
    /// to be already.
    fn list(&mut self, id: &str, record: u64) {
        let after = self.fetch.len();
        self.fetch.entry(id.to_owned()).or_insert(Turn { record, after });
    }

    /// The messages to list next: those the first records brought, up to the one that fills the
    /// batch, with all that one did.
    fn batch(&self) -> Batch {
        let mut turns: Vec<(Turn, &String)> = self.fetch.iter().map(|(id, turn)| (*turn, id)).collect();
        turns.sort_unstable();
        let filled = turns.get(BATCH - 1).map(|(turn, _)| turn.record);
        let cut_at = filled.filter(|filled| turns.last().is_some_and(|(turn, _)| turn.record > *filled));
        let taken = turns.into_iter().take_while(|(turn, _)| cut_at.is_none_or(|cut_at| turn.record <= cut_at));
        Batch { ids: taken.map(|(_, id)| id.clone()).collect(), cut_at }
    }

    /// What the messages Ore holds changed by, but those `listed` whole.
    fn changes(&self, places: &Places, listed: &[String]) -> Vec<(RemoteRef, Change<RemoteMailboxId>)> {
        let listed: HashSet<&String> = listed.iter().collect();
        let changes = self.relabeled.iter().filter(|(id, _)| !listed.contains(id)).map(|(id, labels)| {
            let left = |on: bool| -> Vec<String> {
                labels.iter().filter(|&(_, &is_on)| is_on == on).map(|(label, _)| label.clone()).collect()
            };
            (RemoteRef::new(id.as_str()), labels::change(&left(true), &left(false), places))
        });
        changes.filter(|(_, change)| !change.is_empty()).collect()
    }
}

/// A number Gmail writes as a string.
pub(super) fn number(written: &str) -> Result<u64, ServerError> {
    written.parse().map_err(|_| ServerError::Garbled(format!("Gmail wrote “{written}” for a number.")))
}

#[cfg(test)]
mod tests;
