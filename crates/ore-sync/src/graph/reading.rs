//! Reading Graph: what changed in a folder since Ore last read it, older mail, messages read again,
//! and a message whole.
//!
//! Each folder is read by itself, and Graph keeps a message in one folder at a time, under the same
//! id wherever it moves. A folder read for the first time lists its newest messages, a batch at a
//! time, up to [`FIRST_READ`]; older ones are read back when the person asks, by listing what came
//! before the oldest read so far. Everything from there to the present is the folder's mail here,
//! and the cursor holds where that starts.
//!
//! What changes in the folder is then read in rounds of Graph's delta: each round says what changed
//! since the last, a page at a time, each page a change set with the link to the next as its cursor.
//! A message the round names that Ore holds has its flags read again (a draft, which changes in
//! place on Graph, is read again whole); one Ore lacks is listed when it came within the folder's
//! mail here, and left to reading back when older. A message gone from the folder is looked for by
//! its id: filed elsewhere now, or gone; a draft filed elsewhere is read again whole.
//!
//! The first round says what every message in the folder is, not what changed: it brings in what
//! came while the folder was listed and sets the flags of what Ore holds. Each message the folder
//! holds here is then looked for, a lot at a time, for those that left it unseen ([`SWEEP_LOT`]). A
//! round Graph no longer knows (it forgets them after a while) starts the first round again:
//! Graph's ids never go stale, so nothing here is forgotten.

use std::collections::{BTreeMap, HashMap, HashSet};

use ore_core::{
    ChangeSet, Header, MailboxRole, Reading, RemoteMailboxId, RemoteRef, ServerError, SyncCursor, SyncScope, SyncState,
    Timestamp,
};
use serde::{Deserialize, Serialize};

use super::api::{Api, Got, Page, query, read, segment};
use super::batch::Item;
use super::folders::Folders;
use super::messages::{self, Message};
use crate::session::LONGEST_SOURCE;

/// How many of a folder's newest messages its first read lists: a list's worth several times over.
/// Older ones are read back when asked for.
pub(super) const FIRST_READ: usize = 200;
/// How many messages one change set lists at most when listing or reading back.
const BATCH: usize = 50;
/// How many messages one page of a listing holds: room to pass over those Ore holds.
const LISTING: usize = 100;
/// How many entries one page of a delta round holds. Each says little, so a page holds many.
const DELTA_PAGE: usize = 500;
/// How many of the messages a folder holds here one change set looks for after the first round.
const SWEEP_LOT: usize = 100;
/// What a delta round asks of each message it names: enough to set the flags of one Ore holds, and
/// to tell whether one it lacks is the folder’s mail here. Graph names a message only as one of these
/// changes: `changeKey` does with whatever is written on in a draft.
const DELTA_FIELDS: &str = "receivedDateTime,isRead,isDraft,flag,changeKey";
/// What a cursor this session writes starts with.
const VERSION: &str = "graph1:";

/// How far Ore has read a folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Cursor {
    /// When the oldest message read came, in seconds since 1970: everything from there to the
    /// present is the folder's mail here. None while none has been read.
    pub back: Option<i64>,
    pub phase: Phase,
}

/// What reading a folder on does next.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Phase {
    /// Lists the folder's newest mail, `left` more messages before the first round.
    Listing { left: usize },
    /// Goes on with the first round at `link`; starts it, without one.
    FirstRound { link: Option<String> },
    /// Looks for the messages the folder holds here, by their ids, past `after` (from the first,
    /// without one), before the rounds go on at `next`, where the first round ended.
    Sweeping { after: Option<String>, next: String },
    /// Goes on with the rounds at `link`: the next page of one, or where the next starts.
    Rounds { link: String },
}

impl Cursor {
    /// A folder read for the first time.
    fn first() -> Self {
        Self { back: None, phase: Phase::Listing { left: FIRST_READ } }
    }

    /// The cursor `cursor` writes, when this session wrote it.
    pub fn of(cursor: &SyncCursor) -> Option<Self> {
        serde_json::from_str(cursor.as_str().strip_prefix(VERSION)?).ok()
    }

    #[expect(clippy::expect_used, reason = "a cursor is numbers, strings and plain enums, which JSON always holds")]
    pub fn write(&self) -> SyncCursor {
        let json = serde_json::to_string(self).expect("a cursor is plain data");
        SyncCursor::new(format!("{VERSION}{json}"))
    }

    /// Whether a message that came at `received` is the folder's mail here, the folder read back to
    /// its oldest message or not (`reached_end`).
    pub fn holds(&self, received: Option<&str>, reached_end: bool) -> bool {
        let received = received.and_then(|written| written.parse::<Timestamp>().ok());
        match (self.back, received) {
            _ if reached_end => true,
            (Some(back), Some(received)) => received.as_second() >= back,
            _ => true,
        }
    }
}

/// What changed in `folder` since `state`, as one change set: see the module's description.
pub(super) fn sync(
    api: &Api,
    folders: &Folders,
    folder: &RemoteMailboxId,
    state: &SyncState,
) -> Result<ChangeSet, ServerError> {
    let read = Reader { api, folders, folder, state };
    // A folder read before in words this session doesn't write is listed again: Graph's ids
    // still hold, so what Ore holds is passed over.
    let cursor = state.progress.cursor.as_ref().and_then(Cursor::of).unwrap_or_else(Cursor::first);
    match cursor.phase.clone() {
        Phase::Listing { left } => read.list_on(cursor, left),
        Phase::FirstRound { link } => read.round(cursor, link, Round::First),
        Phase::Sweeping { after, next } => read.sweep(cursor, after, next),
        Phase::Rounds { link } => read.round(cursor, Some(link), Round::Since),
    }
}

/// The newest batch of the mail in `folder` older than the oldest `state` read it back to. Under a
/// cursor this session doesn't write, nothing: the next sync lists the folder again.
pub(super) fn older(
    api: &Api,
    folders: &Folders,
    folder: &RemoteMailboxId,
    state: &SyncState,
) -> Result<ChangeSet, ServerError> {
    let read = Reader { api, folders, folder, state };
    let mut changes = ChangeSet::older(read.scope());
    let Some(cursor) = state.progress.cursor.as_ref().and_then(Cursor::of) else { return Ok(changes) };
    let Some(back) = cursor.back else {
        // Nothing has been read yet: the folder had nothing to read.
        changes.reached_end = true;
        return Ok(changes);
    };
    let step = read.back(Some(back), BATCH)?;
    changes.reached_end = step.reached_end;
    changes.upserts = step.headers;
    changes.cursor = Some(Cursor { back: step.back.or(Some(back)), ..cursor }.write());
    Ok(changes)
}

/// The messages Graph calls by `references`, read again: each it has in a folder Ore shows as an
/// upsert, each other as vanished.
pub(super) fn refetch(api: &Api, folders: &Folders, references: &[RemoteRef]) -> Result<ChangeSet, ServerError> {
    let ids: Vec<String> = references.iter().map(|reference| reference.as_str().to_owned()).collect();
    let mut changes = ChangeSet::new(SyncScope::Account);
    let (headers, gone) = fetch(api, folders, &ids)?;
    changes.upserts = headers;
    changes.vanished = gone;
    Ok(changes)
}

/// `headers`, found outside sync, as change sets of the folders they are filed in: sync reads each
/// folder by itself, and is to take them over with it.
pub(super) fn by_folder(headers: Vec<Header>) -> Vec<ChangeSet> {
    let mut folders: BTreeMap<SyncScope, Vec<Header>> = BTreeMap::new();
    for header in headers {
        // Outlook files a message in one folder.
        let folder = header.mailboxes.first().cloned().map_or(SyncScope::Account, SyncScope::Mailbox);
        folders.entry(folder).or_default().push(header);
    }
    folders.into_iter().map(|(folder, upserts)| ChangeSet { upserts, ..ChangeSet::new(folder) }).collect()
}

/// Whether `message`, filed in `folder`, came within the mail sync has read of the folder by
/// `cursors`, or the folder reads in words this session doesn't write: new mail since, when Ore
/// lacks it, which sync is to bring.
pub(super) fn is_new(message: &Message, folder: &RemoteMailboxId, cursors: &HashMap<SyncScope, SyncCursor>) -> bool {
    match cursors.get(&SyncScope::Mailbox(folder.clone())).map(Cursor::of) {
        None => false,
        Some(None) => true,
        Some(Some(cursor)) => cursor.holds(message.received_date_time.as_deref(), false),
    }
}

/// The whole of message `reference`, as its RFC 5322 source.
pub(super) fn source(api: &Api, reference: &RemoteRef) -> Result<Vec<u8>, ServerError> {
    api.bytes(&format!("/me/messages/{}/$value", segment(reference.as_str())), LONGEST_SOURCE)?
        .ok_or_else(|| ServerError::Refused("Outlook no longer has that message.".to_owned()))
}

/// The headers of the messages `ids` names that Graph keeps in a folder Ore shows, and the names of
/// the rest: gone, or filed where Ore doesn't show.
fn fetch(api: &Api, folders: &Folders, ids: &[String]) -> Result<(Vec<Header>, Vec<RemoteRef>), ServerError> {
    let (found, missing) = messages::fetch(api, ids)?;
    let mut gone: Vec<RemoteRef> = missing.into_iter().map(RemoteRef::new).collect();
    let mut headers = Vec::new();
    for message in &found {
        match message.folder() {
            Some(folder) if folders.shows(&folder) => headers.push(messages::header(message)?),
            _ => gone.push(RemoteRef::new(message.id.as_str())),
        }
    }
    Ok((headers, gone))
}

/// Which round of a folder's delta is read.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Round {
    /// The first, which names every message in the folder.
    First,
    /// One after it, which names what changed since the one before.
    Since,
}

/// What one step back in time read.
struct Step {
    headers: Vec<Header>,
    /// How many messages it listed that Ore lacked.
    listed: usize,
    /// When the oldest message it read came, those Ore holds included: none when it read none.
    back: Option<i64>,
    /// It read the folder's oldest message.
    reached_end: bool,
}

/// Reading one folder.
struct Reader<'r> {
    api: &'r Api,
    folders: &'r Folders,
    folder: &'r RemoteMailboxId,
    state: &'r SyncState,
}

impl Reader<'_> {
    fn scope(&self) -> SyncScope {
        SyncScope::Mailbox(self.folder.clone())
    }

    /// The first read's next batch, back from where `cursor` left it; the first round once it has
    /// listed enough, or the whole folder.
    fn list_on(&self, cursor: Cursor, left: usize) -> Result<ChangeSet, ServerError> {
        let step = self.back(cursor.back, BATCH.min(left))?;
        let left = if step.reached_end { 0 } else { left.saturating_sub(step.listed) };
        let phase = if left > 0 { Phase::Listing { left } } else { Phase::FirstRound { link: None } };
        let mut changes = ChangeSet::new(self.scope());
        changes.reached_end = step.reached_end;
        changes.upserts = step.headers;
        changes.reading = Reading::On { more: true };
        changes.cursor = Some(Cursor { back: step.back.or(cursor.back), phase }.write());
        Ok(changes)
    }

    /// The newest `wanted` of the folder's messages that came at `back` or before (all of them, for
    /// none) and that Ore lacks.
    fn back(&self, back: Option<i64>, wanted: usize) -> Result<Step, ServerError> {
        let size = LISTING.to_string();
        let mut pairs: Vec<(&str, String)> = vec![("$top", size), ("$orderby", "receivedDateTime desc".to_owned())];
        // Graph's dates are in whole seconds: mail in the oldest second read is listed again, and
        // what of it Ore holds passed over.
        let bound = back.and_then(|seconds| Timestamp::from_second(seconds).ok());
        pairs.extend(bound.map(|bound| ("$filter", format!("receivedDateTime le {bound}"))));
        pairs.extend(messages::listed_fields());
        let pairs: Vec<(&str, &str)> = pairs.iter().map(|(name, value)| (*name, value.as_str())).collect();
        let mut at = format!("/me/mailFolders/{}/messages{}", segment(self.folder.as_str()), query(&pairs));
        let mut step = Step { headers: Vec::new(), listed: 0, back: None, reached_end: false };
        loop {
            let page: Page<Message> = match self.api.read(&at, None)? {
                Got::Found(page) => page,
                Got::Missing | Got::Expired => return Err(gone_folder()),
            };
            for message in &page.value {
                let known = self.state.known.contains(&RemoteRef::new(message.id.as_str()));
                if !known && step.listed == wanted {
                    return Ok(step);
                }
                if !known {
                    step.headers.push(messages::header(message)?);
                    step.listed += 1;
                }
                let received = message.received_date_time.as_deref().and_then(|at| at.parse::<Timestamp>().ok());
                step.back = received.map(|received| received.as_second()).or(step.back);
            }
            match page.next_link {
                Some(next) if step.listed < wanted => at = next,
                // Listed to its last page, all of it: the folder's oldest message is read.
                None => {
                    step.reached_end = true;
                    return Ok(step);
                }
                Some(_) => return Ok(step),
            }
        }
    }

    /// The next page of a delta round, from `link`, or from the start of a first round.
    fn round(&self, cursor: Cursor, link: Option<String>, round: Round) -> Result<ChangeSet, ServerError> {
        let start = format!(
            "/me/mailFolders/{}/messages/delta{}",
            segment(self.folder.as_str()),
            query(&[("$select", DELTA_FIELDS)])
        );
        let page: Page<Message> = match self.api.read(link.as_deref().unwrap_or(&start), Some(DELTA_PAGE))? {
            Got::Found(page) => page,
            // Graph forgot the round: the first starts again.
            Got::Expired if link.is_some() => return self.round(cursor, None, Round::First),
            Got::Expired => return Err(ServerError::Garbled("Outlook couldn’t start reading a folder.".to_owned())),
            Got::Missing => return Err(gone_folder()),
        };
        let reached_end = self.state.progress.reached_end;
        let mut changes = ChangeSet::new(self.scope());
        let (mut fetch, mut left) = (Vec::new(), Vec::new());
        for entry in page.value {
            let reference = RemoteRef::new(entry.id.as_str());
            let known = self.state.known.contains(&reference);
            if entry.removed.is_some() {
                if known {
                    left.push(entry.id);
                }
            } else if known && entry.is_draft != Some(true) {
                changes.flags.push((reference, entry.flags()));
            } else if known || cursor.holds(entry.received_date_time.as_deref(), reached_end) {
                fetch.push(entry.id);
            }
        }
        let (headers, gone) = fetch_known(self.api, self.folders, &fetch, &self.state.known)?;
        changes.upserts = headers;
        changes.vanished = gone;
        self.locate(&left, &mut changes)?;
        let more = page.next_link.is_some();
        let phase = match (page.next_link, page.delta_link, round) {
            (Some(next), _, Round::First) => Phase::FirstRound { link: Some(next) },
            (Some(next), _, Round::Since) => Phase::Rounds { link: next },
            // Nothing held here can have left the folder unseen.
            (None, Some(next), Round::First) if self.state.known.is_empty() => Phase::Rounds { link: next },
            (None, Some(next), Round::First) => Phase::Sweeping { after: None, next },
            (None, Some(next), Round::Since) => Phase::Rounds { link: next },
            (None, None, _) => {
                return Err(ServerError::Garbled(
                    "Outlook ended a round of changes without saying where the next starts.".to_owned(),
                ));
            }
        };
        changes.reading = Reading::On { more: more || matches!(phase, Phase::Sweeping { .. }) };
        changes.cursor = Some(Cursor { phase, ..cursor }.write());
        Ok(changes)
    }

    /// The next lot of the messages the folder holds here, past `after`, looked for: each filed
    /// elsewhere now, or gone. The rounds go on at `next` after the last lot.
    fn sweep(&self, cursor: Cursor, after: Option<String>, next: String) -> Result<ChangeSet, ServerError> {
        let mut held: Vec<&str> = self
            .state
            .known
            .iter()
            .map(RemoteRef::as_str)
            .filter(|id| after.as_deref().is_none_or(|after| *id > after))
            .collect();
        held.sort_unstable();
        let lot: Vec<String> = held.iter().take(SWEEP_LOT).map(|id| (*id).to_owned()).collect();
        let ends = held.len() <= SWEEP_LOT;
        let mut changes = ChangeSet::new(self.scope());
        self.locate(&lot, &mut changes)?;
        let phase = match lot.last() {
            Some(last) if !ends => Phase::Sweeping { after: Some(last.clone()), next },
            _ => Phase::Rounds { link: next },
        };
        changes.reading = Reading::On { more: !ends };
        changes.cursor = Some(Cursor { phase, ..cursor }.write());
        Ok(changes)
    }

    /// Where each of `ids`, messages Ore holds in the folder, is now, into `changes`: those filed
    /// in another folder Ore shows are placed there, the rest vanish. One that left Drafts is read
    /// again whole: sent elsewhere, it is no draft any more, and says what it was sent saying.
    fn locate(&self, ids: &[String], changes: &mut ChangeSet) -> Result<(), ServerError> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Filed {
            #[serde(default)]
            parent_folder_id: Option<String>,
        }
        let items: Vec<Item> = ids
            .iter()
            .map(|id| Item::get(format!("/me/messages/{}{}", segment(id), query(&[("$select", "parentFolderId")]))))
            .collect();
        let drafts = self.folders.role(self.folder) == Some(MailboxRole::Drafts);
        let mut sent = Vec::new();
        for (id, answer) in ids.iter().zip(self.api.batch(&items)?) {
            let reference = RemoteRef::new(id.as_str());
            let folder = match answer? {
                Some(body) => read::<Filed>(&body)?.parent_folder_id.map(RemoteMailboxId::new),
                None => None,
            };
            match folder {
                Some(folder) if folder == *self.folder => {}
                Some(folder) if drafts && self.folders.shows(&folder) => sent.push(id.clone()),
                Some(folder) if self.folders.shows(&folder) => changes.placements.push((reference, vec![folder])),
                _ => changes.vanished.push(reference),
            }
        }
        let (headers, gone) = fetch_known(self.api, self.folders, &sent, &self.state.known)?;
        changes.upserts.extend(headers);
        changes.vanished.extend(gone);
        Ok(())
    }
}

/// The headers of the messages `ids` names, as [`fetch`] reads them; of the rest, the names of those
/// Ore holds (`known`): one Ore lacks that is gone already is nothing to it.
fn fetch_known(
    api: &Api,
    folders: &Folders,
    ids: &[String],
    known: &HashSet<RemoteRef>,
) -> Result<(Vec<Header>, Vec<RemoteRef>), ServerError> {
    let (headers, mut gone) = fetch(api, folders, ids)?;
    gone.retain(|reference| known.contains(reference));
    Ok((headers, gone))
}

fn gone_folder() -> ServerError {
    ServerError::Refused("Outlook no longer has this folder.".to_owned())
}

#[cfg(test)]
mod tests;
