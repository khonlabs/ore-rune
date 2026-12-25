//! Reading Graph: what changed in a folder since Ore last read it, older mail, messages read again,
//! and a message whole.
//!
//! Each folder is read by itself, and Graph keeps a message in one folder at a time, under the same
//! id wherever it moves. A folder read for the first time lists its newest messages, a batch at a
//! time, up to [`FIRST_READ`]; older ones are read back when the person asks, by listing what came
//! before the oldest read so far. Everything from there to the present is the folder's mail here,
//! and the cursor holds where that starts ([`Cursor`]).
//!
//! What changes in the folder is then read in rounds of Graph's delta: each round says what changed
//! since the last, a page at a time. It names messages, and may say no more of one than that its flags
//! changed, or that it left, even where it came back since. So a round is taken at its word on the flags
//! of a message Ore holds, on those it says alone; every other message it names is asked for by its id
//! ([`Reader::look`]), a lot at a time, which says where it is and how it stands. One it wouldn't describe
//! keeps no other from being read: it is asked for by itself later ([`ChangeSet::left_out`]).
//!
//! The first round says what every message in the folder is, not what changed: it brings in what
//! came while the folder was listed and sets the flags of what Ore holds. Each message the folder
//! holds here is then looked for, a lot at a time, for those that left it unseen ([`SWEEP_LOT`]). A
//! round Graph no longer knows (it forgets them after a while) starts the first round again:
//! Graph's ids never go stale, so nothing here is forgotten. A folder of a hundred thousand messages
//! takes minutes to say so much: what comes to it meanwhile is listed beside ([`Reader::keep_up`]), for
//! the rest to wait until the other folders are read.

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashSet};

use ore_core::{
    ChangeSet, Header, MailboxRole, Reading, RemoteMailboxId, RemoteRef, ServerError, SyncScope, SyncState, Timestamp,
};
use serde::Deserialize;

use super::api::{Api, Got, Page, query, read, segment};
use super::batch::Item;
use super::cursor::{Cursor, Phase, Telling};
use super::folders::{Cabinet, is_yet_to_be};
use super::messages::{self, Fetched, Message};
use crate::session::LONGEST_SOURCE;

/// How many messages one change set lists or asks for by their ids at most.
const BATCH: usize = 50;
/// How many messages one page of a listing holds: room to pass over those Ore holds.
const LISTING: usize = 100;
/// How many entries one page of a delta round holds. Each says little, so a page holds many.
const DELTA_PAGE: usize = 500;
/// How many of the messages a folder holds here one change set looks for after the first round.
const SWEEP_LOT: usize = 100;
/// The most messages a page of a round names that are taken for what someone did by hand, moving old
/// mail about: each is worth asking for. More at once are a mailbox tidied or imported, left to reading
/// back and to the survey of the account ([`surveying`](super::surveying)).
const BY_HAND: usize = 50;

/// What a delta round says of a message.
#[derive(Deserialize)]
#[serde(untagged)]
enum Entry {
    Said(Box<Message>),
    /// Something Ore can't read.
    Unread {
        id: String,
    },
}

/// What changed in `folder` since `state`, as one change set: see the module's description.
pub(super) fn sync(
    api: &Api,
    cabinet: &Cabinet,
    folder: &RemoteMailboxId,
    state: &SyncState,
) -> Result<ChangeSet, ServerError> {
    let read = Reader { api, cabinet, folder, state };
    // A folder read before in words this session doesn't write is listed again: Graph's ids
    // still hold, so what Ore holds is passed over.
    let cursor = state.progress.cursor.as_ref().and_then(Cursor::of).unwrap_or_else(Cursor::first);
    if is_yet_to_be(folder) {
        return Ok(ChangeSet { reached_end: true, ..ChangeSet::new(read.scope()) });
    }
    let cursor = read.set_right(cursor)?;
    if !cursor.named.is_empty() {
        return read.look_on(ChangeSet::new(read.scope()), cursor);
    }
    let went = match cursor.phase.clone() {
        Phase::Listing { left } => return read.list_on(cursor, left),
        Phase::FirstRound { link: None } => read.first_round(cursor.clone()),
        Phase::FirstRound { link: Some(link) } => match read.page(&link) {
            Ok(Some(page)) => read.round(cursor.clone(), page, Round::First),
            // Graph won't go on with the round, which starts again with the next pass: one it never
            // goes on with is asked for no more often.
            Ok(None) => return read.paused(Cursor { phase: Phase::FirstRound { link: None }, ..cursor }),
            Err(why) => Err(why),
        },
        Phase::Sweeping { after, next } => read.sweep(cursor.clone(), after, next),
        Phase::Round { link } | Phase::Rounds { link } => match read.page(&link) {
            Ok(Some(page)) => read.round(cursor.clone(), page, Round::Since),
            // Graph forgot the round.
            Ok(None) => read.first_round(cursor.clone()),
            Err(why) => Err(why),
        },
    };
    went.or_else(|why| if why.stops_all() { Err(why) } else { read.without_a_round(cursor, why) })
}

/// The newest batch of the mail in `folder` older than the oldest `state` read it back to. Under a
/// cursor this session doesn't write, nothing: the next sync lists the folder again.
pub(super) fn older(
    api: &Api,
    cabinet: &Cabinet,
    folder: &RemoteMailboxId,
    state: &SyncState,
) -> Result<ChangeSet, ServerError> {
    let read = Reader { api, cabinet, folder, state };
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
    changes.left_out = step.left_out;
    changes.cursor = Some(Cursor { back: step.back.or(Some(back)), ..cursor }.write());
    Ok(changes)
}

/// The messages Graph calls by `references`, read again by their names: each it has in a folder Ore shows
/// as an upsert there, each it hasn't, or has elsewhere, as vanished, and each it wouldn't say of left out.
pub(super) fn refetch(api: &Api, cabinet: &Cabinet, references: &[RemoteRef]) -> Result<Vec<ChangeSet>, ServerError> {
    let ids: Vec<String> = references.iter().map(|reference| reference.as_str().to_owned()).collect();
    let Fetched { found, missing, unsaid } = messages::fetch(api, &ids)?;
    let mut rest = ChangeSet::new(SyncScope::Account);
    rest.vanished.extend(missing.into_iter().map(RemoteRef::new));
    rest.left_out.extend(unsaid.into_iter().map(RemoteRef::new));
    let mut headers = Vec::new();
    for message in &found {
        match message.folder() {
            Some(folder) if cabinet.shows(api, &folder)? => headers.push(messages::header(message, folder)),
            _ => rest.vanished.push(RemoteRef::new(message.id.as_str())),
        }
    }
    let mut read = by_folder(headers);
    read.push(rest);
    Ok(read)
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

/// The whole of message `reference`, as its RFC 5322 source.
pub(super) fn source(api: &Api, reference: &RemoteRef) -> Result<Vec<u8>, ServerError> {
    api.bytes(&format!("/me/messages/{}/$value", segment(reference.as_str())), LONGEST_SOURCE)?
        .ok_or_else(|| ServerError::Refused("Outlook no longer has that message.".to_owned()))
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
#[derive(Default)]
struct Step {
    headers: Vec<Header>,
    /// The messages it listed that Graph wouldn't describe.
    left_out: Vec<RemoteRef>,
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
    cabinet: &'r Cabinet,
    folder: &'r RemoteMailboxId,
    state: &'r SyncState,
}

impl Reader<'_> {
    fn scope(&self) -> SyncScope {
        SyncScope::Mailbox(self.folder.clone())
    }

    /// `cursor`, for what the folder is: the first round starts again in Drafts, where the rounds under
    /// way don't tell of what is written on.
    fn set_right(&self, cursor: Cursor) -> Result<Cursor, ServerError> {
        let is_under_way = !matches!(cursor.phase, Phase::Listing { .. } | Phase::FirstRound { link: None });
        if is_under_way && cursor.telling == Telling::Flags && self.telling()? == Telling::Drafts {
            return Ok(Cursor { phase: Phase::FirstRound { link: None }, named: Vec::new(), ..cursor });
        }
        Ok(cursor)
    }

    /// What the folder's rounds are to tell of.
    fn telling(&self) -> Result<Telling, ServerError> {
        let folders = self.cabinet.folders(self.api)?;
        let role = folders.mailbox(self.folder).map(|mailbox| mailbox.role);
        Ok(if role == Some(MailboxRole::Drafts) { Telling::Drafts } else { Telling::Flags })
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
        changes.left_out = step.left_out;
        Ok(self.left_at(changes, &Cursor { back: step.back.or(cursor.back), phase, ..cursor }))
    }

    /// The newest `wanted` of the folder's messages that came at `back` or before (all of them, for
    /// none) and that Ore lacks. Where Graph can't describe a page of them, which one message is enough
    /// for, they are listed by name alone and each asked for by itself.
    fn back(&self, back: Option<i64>, wanted: usize) -> Result<Step, ServerError> {
        let described = self.back_by(back, wanted, messages::listed_fields());
        let why = match described {
            Ok((mut step, lacked)) => {
                step.headers = lacked.iter().map(|m| messages::header(m, self.folder_of(m))).collect();
                return Ok(step);
            }
            Err(why) if why.stops_all() => return Err(why),
            Err(why) => why,
        };
        let names = vec![("$select", "receivedDateTime".to_owned())];
        let (mut step, lacked) =
            self.back_by(back, wanted, names).map_err(|error| if error.stops_all() { error } else { why })?;
        let ids: Vec<String> = lacked.into_iter().map(|message| message.id).collect();
        let Fetched { found, unsaid, .. } = messages::fetch(self.api, &ids)?;
        step.headers = found.iter().map(|m| messages::header(m, self.folder_of(m))).collect();
        step.left_out = unsaid.into_iter().map(RemoteRef::new).collect();
        Ok(step)
    }

    /// The messages [`back`](Self::back) is asked for, each with what `fields` ask of it, and the step that
    /// lists them, none of them in it yet.
    fn back_by(
        &self,
        back: Option<i64>,
        wanted: usize,
        fields: Vec<(&'static str, String)>,
    ) -> Result<(Step, Vec<Message>), ServerError> {
        let size = LISTING.to_string();
        let mut pairs: Vec<(&str, String)> = vec![("$top", size), ("$orderby", "receivedDateTime desc".to_owned())];
        // Graph says when a message came to the second, and goes by when it did within it: mail of the
        // oldest second read is listed again, all of it, and what of it Ore holds passed over.
        let past = back.and_then(|seconds| Timestamp::from_second(seconds + 1).ok());
        pairs.extend(past.map(|past| ("$filter", format!("receivedDateTime lt {past}"))));
        pairs.extend(fields);
        let pairs: Vec<(&str, &str)> = pairs.iter().map(|(name, value)| (*name, value.as_str())).collect();
        let mut at = format!("/me/mailFolders/{}/messages{}", segment(self.folder.as_str()), query(&pairs));
        let (mut step, mut lacked) = (Step::default(), Vec::new());
        loop {
            let page: Page<Message> = match self.api.read(&at, None)? {
                Got::Found(page) => page,
                Got::Missing | Got::Expired => return Err(gone_folder()),
            };
            for message in page.value {
                let wants = self.state.wants(&RemoteRef::new(message.id.as_str()));
                if wants && step.listed == wanted {
                    return Ok((step, lacked));
                }
                step.back = message.received().map(Timestamp::as_second).or(step.back);
                if wants {
                    step.listed += 1;
                    lacked.push(message);
                }
            }
            match page.next_link {
                Some(next) if step.listed < wanted => at = next,
                // Listed to its last page, all of it: the folder's oldest message is read.
                None => {
                    step.reached_end = true;
                    return Ok((step, lacked));
                }
                Some(_) => return Ok((step, lacked)),
            }
        }
    }

    /// The page of a round `link` leads to: none where Graph knows it no more, or won't go on from it.
    fn page(&self, link: &str) -> Result<Option<Page<Entry>>, ServerError> {
        match self.api.read(link, Some(DELTA_PAGE)) {
            Ok(Got::Found(page)) => Ok(Some(page)),
            Ok(Got::Missing | Got::Expired) | Err(ServerError::Refused(_)) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// The first page of a first round, after `cursor`.
    fn first_round(&self, cursor: Cursor) -> Result<ChangeSet, ServerError> {
        let telling = self.telling()?;
        let fields = query(&[("$select", telling.fields())]);
        let start = format!("/me/mailFolders/{}/messages/delta{fields}", segment(self.folder.as_str()));
        match self.api.read(&start, Some(DELTA_PAGE))? {
            Got::Found(page) => self.round(Cursor { telling, ..cursor }, page, Round::First),
            Got::Expired => Err(ServerError::Garbled("Outlook couldn’t start reading a folder.".to_owned())),
            Got::Missing => Err(gone_folder()),
        }
    }

    /// What `page` of a round says: the flags of what Ore holds as they are said, the rest by asking for
    /// the messages it names.
    fn round(&self, cursor: Cursor, page: Page<Entry>, round: Round) -> Result<ChangeSet, ServerError> {
        let Page { value: entries, next_link, delta_link } = page;
        let phase = match (next_link, delta_link, round) {
            (Some(next), _, Round::First) => Phase::FirstRound { link: Some(next) },
            (Some(next), _, Round::Since) => Phase::Round { link: next },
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
        let mut changes = ChangeSet::new(self.scope());
        let named = self.name(entries, &cursor, round, &mut changes);
        self.look_on(changes, Cursor { phase, named, ..cursor })
    }

    /// What `entries` say of the flags of the messages Ore holds, into `changes`, and the messages to be
    /// asked for by their ids: mail that came first, the newest first.
    fn name(&self, entries: Vec<Entry>, cursor: &Cursor, round: Round, changes: &mut ChangeSet) -> Vec<String> {
        let reached_end = self.state.progress.reached_end;
        let (mut came, mut held, mut stray) = (Vec::new(), Vec::new(), Vec::new());
        for entry in entries {
            let entry = match entry {
                Entry::Said(entry) => *entry,
                Entry::Unread { id } => {
                    held.push(id);
                    continue;
                }
            };
            let reference = RemoteRef::new(entry.id.as_str());
            let is_here = self.state.known.contains(&reference) && !self.state.stand_ins.contains(&reference);
            let received = entry.received();
            if is_here && received.is_some_and(|received| self.state.progress.is_new(received)) {
                changes.came.get_or_insert_default().push(reference.clone());
            }
            let is_draft = entry.is_draft == Some(true) || self.state.drafts.contains(&reference);
            match received {
                _ if is_here && entry.removed.is_none() && !is_draft => {
                    changes.changed.push((reference, entry.flags_said()));
                }
                _ if self.state.known.contains(&reference) => held.push(entry.id),
                Some(received) if cursor.holds(received, reached_end) => came.push((received, entry.id)),
                // Old mail, moved here or changed here, or mail that left, and may be back.
                _ if round == Round::Since => stray.push(entry.id),
                _ => {}
            }
        }
        came.sort_by_key(|(received, _)| Reverse(*received));
        if stray.len() > BY_HAND {
            stray.clear();
        }
        let mut seen = HashSet::new();
        let named = came.into_iter().map(|(_, id)| id).chain(held).chain(stray);
        named.filter(|id| seen.insert(id.clone())).collect()
    }

    /// `changes`, with the next lot of the messages `cursor` names.
    fn look_on(&self, mut changes: ChangeSet, mut cursor: Cursor) -> Result<ChangeSet, ServerError> {
        let later = cursor.named.split_off(cursor.named.len().min(BATCH));
        let lot = std::mem::replace(&mut cursor.named, later);
        self.look(&lot, &mut changes)?;
        if !cursor.has_caught_up() && cursor.named.is_empty() {
            changes.all_since = self.keep_up(&mut changes)?;
        }
        Ok(self.left_at(changes, &cursor))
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
        let mut changes = ChangeSet::new(self.scope());
        self.look(&lot, &mut changes)?;
        let phase = if held.len() <= SWEEP_LOT {
            Phase::Rounds { link: next }
        } else {
            changes.all_since = self.keep_up(&mut changes)?;
            Phase::Sweeping { after: lot.last().cloned(), next }
        };
        Ok(self.left_at(changes, &Cursor { phase, ..cursor }))
    }

    /// The folder left at `cursor` until the next pass, but for what came to it lately.
    fn paused(&self, cursor: Cursor) -> Result<ChangeSet, ServerError> {
        let mut changes = ChangeSet::new(self.scope());
        self.keep_up(&mut changes)?;
        let mut changes = self.left_at(changes, &cursor);
        changes.reading = Reading::On { more: false };
        Ok(changes)
    }

    /// What came to the folder lately, Graph giving no round of it for `why`, which is told with it: a
    /// mailbox with no room left may have none for what a round is to go on from, and is read all the
    /// same (<https://learn.microsoft.com/en-us/graph/api/mailfolder-delta>). The rounds go on from `cursor`
    /// with the next pass.
    fn without_a_round(&self, cursor: Cursor, why: ServerError) -> Result<ChangeSet, ServerError> {
        let mut changes = ChangeSet::new(self.scope());
        match self.keep_up(&mut changes) {
            Err(error) if error.stops_all() => return Err(error),
            Ok(_) if !changes.upserts.is_empty() => {}
            _ => return Err(why),
        }
        let changes = self.left_at(changes, &cursor);
        Ok(ChangeSet { reading: Reading::On { more: true }, refused: Some(why), ..changes })
    }

    /// The newest mail in the folder that Ore lacks, into `changes`: it came since the round under way
    /// started, which says only what the folder held then, or is yet to be named by it. Since when all
    /// that came is in, where that can be told: all of it, where Ore held the newest there are already.
    fn keep_up(&self, changes: &mut ChangeSet) -> Result<Option<Timestamp>, ServerError> {
        let top = BATCH.to_string();
        let asked = [("$top", top.as_str()), ("$orderby", "receivedDateTime desc"), ("$select", "receivedDateTime")];
        let at = format!("/me/mailFolders/{}/messages{}", segment(self.folder.as_str()), query(&asked));
        let Some(newest) = self.api.list::<Message>(&at, BATCH)? else { return Ok(None) };
        let oldest = newest.last().and_then(Message::received);
        let lacked = newest.into_iter().map(|message| RemoteRef::new(message.id));
        let lacked: Vec<RemoteRef> = lacked.filter(|reference| self.state.wants(reference)).collect();
        if lacked.is_empty() {
            return Ok(Some(Timestamp::UNIX_EPOCH));
        }
        let brought: HashSet<&RemoteRef> = changes.upserts.iter().map(|header| &header.reference).collect();
        let yet = lacked.iter().filter(|reference| !brought.contains(reference));
        let yet: Vec<String> = yet.map(|reference| reference.as_str().to_owned()).collect();
        self.look(&yet, changes)?;
        Ok(oldest)
    }

    /// What the messages `ids` names are now, into `changes`. One Ore holds in the folder stands as Graph
    /// says, wherever it is filed, and vanishes where it is gone, or filed where Ore doesn't show. One Ore
    /// lacks is listed when it is in this folder: in another, that folder's rounds name it.
    fn look(&self, ids: &[String], changes: &mut ChangeSet) -> Result<(), ServerError> {
        // What a draft says changes too, as it is written on or sent; and what Ore filed as a message
        // was sent isn't the server's word on it.
        let stands = |id: &&String| {
            let reference = RemoteRef::new(id.as_str());
            let is_whole = self.state.stand_ins.contains(&reference) || self.state.drafts.contains(&reference);
            self.state.known.contains(&reference) && !is_whole
        };
        let (held, whole): (Vec<&String>, Vec<&String>) = ids.iter().partition(stands);
        let mut whole: Vec<String> = whole.into_iter().cloned().collect();
        whole.extend(self.locate(&held, changes)?);
        let Fetched { found, missing, unsaid } = messages::fetch(self.api, &whole)?;
        for message in &found {
            let reference = RemoteRef::new(message.id.as_str());
            let folder = self.folder_of(message);
            let is_here = self.state.known.contains(&reference);
            if folder == *self.folder || (is_here && self.cabinet.shows(self.api, &folder)?) {
                changes.upserts.push(messages::header(message, folder));
            } else if is_here {
                changes.vanished.push(reference);
            }
        }
        let missing = missing.into_iter().map(RemoteRef::new);
        changes.vanished.extend(missing.filter(|reference| self.state.known.contains(reference)));
        changes.left_out.extend(unsaid.into_iter().map(RemoteRef::new));
        Ok(())
    }

    /// Where each of `ids`, messages Ore holds in the folder, is now and how it is flagged, into
    /// `changes`; the ids of those that are drafts, which are to be read whole.
    fn locate(&self, ids: &[&String], changes: &mut ChangeSet) -> Result<Vec<String>, ServerError> {
        let fields = query(&[("$select", "parentFolderId,isRead,isDraft,flag")]);
        let items: Vec<Item> =
            ids.iter().map(|id| Item::get(format!("/me/messages/{}{fields}", segment(id)))).collect();
        let mut drafts = Vec::new();
        for (id, answer) in ids.iter().zip(self.api.batch(&items)?) {
            let reference = RemoteRef::new(id.as_str());
            let message = match answer.and_then(|body| body.map(|body| read::<Message>(&body)).transpose()) {
                Ok(Some(message)) => message,
                Ok(None) => {
                    changes.vanished.push(reference);
                    continue;
                }
                Err(_) => {
                    changes.left_out.push(reference);
                    continue;
                }
            };
            let folder = self.folder_of(&message);
            if message.is_draft == Some(true) {
                drafts.push((*id).clone());
            } else if folder != *self.folder && !self.cabinet.shows(self.api, &folder)? {
                changes.vanished.push(reference);
            } else {
                changes.changed.push((reference.clone(), message.flags_said()));
                if folder != *self.folder {
                    changes.placements.push((reference, vec![folder]));
                }
            }
        }
        Ok(drafts)
    }

    /// The folder `message`, one that was found here, is filed in.
    fn folder_of(&self, message: &Message) -> RemoteMailboxId {
        message.folder().unwrap_or_else(|| self.folder.clone())
    }

    /// `changes` of the folder, read on as far as `cursor`. Of the messages in them, those dated since
    /// the folder was first read came, whatever else brought them here now.
    fn left_at(&self, mut changes: ChangeSet, cursor: &Cursor) -> ChangeSet {
        let came = |header: &&Header| {
            self.state.progress.is_new(header.received) && !self.state.let_go.contains(&header.reference)
        };
        let brought = changes.upserts.iter().filter(came).map(|header| header.reference.clone());
        changes.came.get_or_insert_default().extend(brought);
        changes.reading = Reading::On { more: !cursor.has_caught_up() };
        changes.cursor = Some(cursor.write());
        changes
    }
}

fn gone_folder() -> ServerError {
    ServerError::Refused("Outlook no longer has this folder.".to_owned())
}

#[cfg(test)]
mod tests;
