//! Reading Gmail: what changed in the account since Ore last read it, older mail, messages read
//! again, and a message whole.
//!
//! Gmail is read as one scope, the whole account, Spam and Trash included. Gmail numbers each
//! change it keeps a history of, and the cursor holds the number Ore has read the history up to. A
//! first read takes that number before it lists anything, so whatever changes while it lists is
//! read after; it then lists the newest messages, a batch at a time, up to [`FIRST_READ`]. Each
//! read after takes the history since, a page at a time: messages that came are listed, labels
//! changed are filed and sorted again, messages deleted vanish. A history Gmail no longer keeps (it keeps
//! about a week of it) resets the scope, read anew.
//!
//! Older mail is read back a batch at a time by listing what came before the oldest message read
//! so far, which the cursor also holds. A message is listed from what Gmail says of it without its
//! bodies ([`messages`](super::messages)), many at a time in batches.

use std::collections::HashSet;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ore_core::{ChangeSet, Header, Reading, RemoteRef, ServerError, SyncCursor, SyncScope, SyncState};
use serde::Deserialize;

use super::api::{Api, cost, query};
use super::categories;
use super::labels::{self, Places, SPAM, TRASH};
use super::messages::{self, Message};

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
pub(super) fn sync(api: &Api, places: &Places, state: &SyncState) -> Result<ChangeSet, ServerError> {
    let mut changes = ChangeSet::new(SyncScope::Account);
    let cursor = match state.progress.cursor.as_ref().map(Cursor::of) {
        None => return first_read(api, places, &state.known, changes),
        // Read before in words this session doesn't write: the account is read anew.
        Some(None) => return reset(api, places, changes),
        Some(Some(cursor)) => cursor,
    };
    if !cursor.sorted {
        // Asked for before the history is, which says what Gmail sorts again from here on.
        changes.categories = categories::sorted(api, &state.known)?;
    }
    let cursor = Cursor { sorted: true, ..cursor };
    if cursor.first_left > 0 {
        read_on_first(api, places, &state.known, cursor, changes)
    } else {
        history(api, places, state, cursor, changes)
    }
}

/// The newest batch of the account's mail older than the oldest `state` read it back to. Under a
/// cursor this session doesn't write, nothing: the next sync reads the account anew.
pub(super) fn older(api: &Api, places: &Places, state: &SyncState) -> Result<ChangeSet, ServerError> {
    let mut changes = ChangeSet::older(SyncScope::Account);
    let Some(cursor) = state.progress.cursor.as_ref().and_then(Cursor::of) else { return Ok(changes) };
    let Some(back) = cursor.back else {
        // Nothing has been read yet: the account had nothing to read.
        changes.reached_end = true;
        return Ok(changes);
    };
    let step = read_back(api, places, &state.known, Some(back), BATCH)?;
    changes.reached_end = step.reached_end;
    changes.cursor = Some(Cursor { back: step.back.or(cursor.back), ..cursor }.write());
    changes.upserts = step.headers;
    Ok(changes)
}

/// The messages Gmail calls by `references`, read again: each it has as an upsert, each it hasn't
/// as vanished.
pub(super) fn refetch(api: &Api, places: &Places, references: &[RemoteRef]) -> Result<ChangeSet, ServerError> {
    let ids: Vec<String> = references.iter().map(|reference| reference.as_str().to_owned()).collect();
    let (headers, missing) = fetch(api, places, &ids)?;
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
fn fetch(api: &Api, places: &Places, ids: &[String]) -> Result<(Vec<Header>, Vec<String>), ServerError> {
    let (found, missing) = messages::fetch(api, ids)?;
    let headers = found.iter().map(|message| messages::header(message, places)).collect::<Result<_, _>>()?;
    Ok((headers, missing))
}

/// The account read anew: what it held is forgotten, and its newest mail read again.
fn reset(api: &Api, places: &Places, mut changes: ChangeSet) -> Result<ChangeSet, ServerError> {
    changes.reset = true;
    first_read(api, places, &HashSet::new(), changes)
}

/// The first read's first batch, from the history's number now.
fn first_read(
    api: &Api,
    places: &Places,
    known: &HashSet<RemoteRef>,
    changes: ChangeSet,
) -> Result<ChangeSet, ServerError> {
    let cursor = Cursor { history: history_now(api)?, back: None, first_left: FIRST_READ, sorted: true };
    read_on_first(api, places, known, cursor, changes)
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
    places: &Places,
    known: &HashSet<RemoteRef>,
    cursor: Cursor,
    mut changes: ChangeSet,
) -> Result<ChangeSet, ServerError> {
    let step = read_back(api, places, known, cursor.back, BATCH.min(cursor.first_left))?;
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
    places: &Places,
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
    let (headers, _) = fetch(api, places, &ids)?;
    let back = headers.iter().map(|header| header.received.as_millisecond()).min();
    Ok(Step { listed: ids.len(), headers, back, reached_end })
}

/// The history since `cursor`, one page of it, folded into one change set.
fn history(
    api: &Api,
    places: &Places,
    state: &SyncState,
    cursor: Cursor,
    mut changes: ChangeSet,
) -> Result<ChangeSet, ServerError> {
    let start = cursor.history.to_string();
    let size = HISTORY_PAGE.to_string();
    let path = format!("/history{}", query(&[("startHistoryId", &start), ("maxResults", &size)]));
    let Some(page) = api.get::<History>(&path, cost::HISTORY)? else {
        // Gmail no longer keeps the history from there.
        return reset(api, places, changes);
    };
    let mut fold = Fold::default();
    let mut read_to = cursor.history;
    let mut cut_short = false;
    for record in &page.history {
        fold.take(record, &state.known, places);
        read_to = number(&record.id)?;
        if fold.fetch.len() >= BATCH {
            cut_short = true;
            break;
        }
    }
    let more = cut_short || page.next_page_token.is_some();
    if !more {
        read_to = number(&page.history_id)?;
    }
    let (headers, missing) = fetch(api, places, &fold.fetch)?;
    let known = |id: &String| state.known.contains(&RemoteRef::new(id.as_str()));
    changes.upserts = headers;
    changes.vanished =
        fold.deleted.iter().chain(&missing).filter(|id| known(id)).map(|id| RemoteRef::new(id.as_str())).collect();
    for (id, labels) in fold.labels {
        let message = RemoteRef::new(id);
        changes.flags.push((message.clone(), labels::flags(&labels)));
        changes.placements.push((message.clone(), places.filed(&labels)));
        changes.categories.push((message, categories::of(&labels)));
    }
    changes.reading = Reading::On { more };
    changes.cursor = Some(Cursor { history: read_to, ..cursor }.write());
    Ok(changes)
}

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

#[derive(Deserialize)]
struct Touched {
    message: Message,
}

/// A message labels were put on or taken off: the labels it carries now, and those that changed.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Relabeled {
    message: Message,
    #[serde(default)]
    label_ids: Vec<String>,
}

/// Records of the history taken in order, as what they come to: messages to list, the labels of
/// messages Ore holds, and messages gone.
#[derive(Default)]
struct Fold {
    /// Messages to list, read whole as they are now: in the order they came.
    fetch: Vec<String>,
    /// The labels each message Ore holds carries now.
    labels: Vec<(String, Vec<String>)>,
    deleted: HashSet<String>,
}

impl Fold {
    fn take(&mut self, record: &Record, known: &HashSet<RemoteRef>, places: &Places) {
        for added in &record.messages_added {
            let id = &added.message.id;
            self.deleted.remove(id);
            self.forget_labels(id);
            if !self.fetch.contains(id) {
                self.fetch.push(id.clone());
            }
        }
        for deleted in &record.messages_deleted {
            let id = &deleted.message.id;
            self.fetch.retain(|listed| listed != id);
            self.forget_labels(id);
            self.deleted.insert(id.clone());
        }
        for changed in &record.labels_added {
            // A message Ore lacks that was filed anew (moved to the Inbox, labelled) is listed.
            let filed_anew = !places.filed(&changed.label_ids).is_empty();
            self.relabeled(&changed.message, known, filed_anew);
        }
        for changed in &record.labels_removed {
            // A message Ore lacks taken out of Spam or Trash is back among the rest, and listed.
            let restored = changed.label_ids.iter().any(|label| label == SPAM || label == TRASH);
            self.relabeled(&changed.message, known, restored);
        }
    }

    /// `message` now carries the labels it says: kept for one Ore holds, and listed, when `wanted`,
    /// for one it lacks.
    fn relabeled(&mut self, message: &Message, known: &HashSet<RemoteRef>, wanted: bool) {
        let id = &message.id;
        if self.fetch.contains(id) || self.deleted.contains(id) {
            return;
        }
        if known.contains(&RemoteRef::new(id.as_str())) {
            self.forget_labels(id);
            self.labels.push((id.clone(), message.label_ids.clone()));
        } else if wanted {
            self.fetch.push(id.clone());
        }
    }

    fn forget_labels(&mut self, id: &str) {
        self.labels.retain(|(labelled, _)| labelled != id);
    }
}

/// A number Gmail writes as a string.
pub(super) fn number(written: &str) -> Result<u64, ServerError> {
    written.parse().map_err(|_| ServerError::Garbled(format!("Gmail wrote “{written}” for a number.")))
}

#[cfg(test)]
mod tests;
