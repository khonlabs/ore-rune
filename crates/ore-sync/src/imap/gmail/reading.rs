//! Reading a Gmail account over IMAP, as one scope: what changed in All Mail, Trash and Spam
//! since Ore last read them, messages read again, and older mail.
//!
//! Each folder is read as an IMAP session reads a mailbox (see [`super::super::reading`]), by the
//! UIDs its messages have there; a sync reads the next batch of the first folder with mail still
//! to list, and only once none has does it hold what they have against what Ore holds: the messages
//! gone go, those Ore should have and lacks are listed, and the flags and labels changed since the
//! pass before the last are read, or those of all it holds once Gmail shows a label it didn't before. A folder read under another name or UIDVALIDITY than now is
//! read anew, the messages named under the old one gone from Ore. While Gmail won't open Trash or
//! Spam the rest is read without it, its messages left as Ore holds them; only All Mail, which holds
//! the rest of the account, stops the sync. Each message is listed with
//! its labels, which file it in the account's mailboxes, and the conversation Gmail puts it in
//! (X-GM-THRID).

use std::collections::{BTreeMap, HashSet};

use ore_core::{ChangeSet, Header, Reading, RemoteMailboxId, RemoteRef, ServerError, SyncScope, SyncState};
use ore_imap::Fetch;

use super::super::link::{Choose, Dial, Link};
use super::super::names::{Cursor, Name};
use super::super::outline;
use super::super::pass::Pass;
use super::super::reading::{BATCH, gone, list_with, older_batch};
use super::cursor::{AccountCursor, FolderRead};
use super::places::{Folder, Opening, Places};

/// What a message is listed with besides what every IMAP message is.
const GMAIL_ITEMS: &str = " X-GM-LABELS X-GM-THRID";

/// What Gmail says of a message besides what every IMAP server says.
struct Gmailed {
    labels: Vec<Vec<u8>>,
    thread: Option<u64>,
}

impl Gmailed {
    fn of(fetch: &Fetch) -> Self {
        Self { labels: fetch.gmail_labels().map(<[Vec<u8>]>::to_vec).unwrap_or_default(), thread: fetch.gmail_thread() }
    }
}

/// Trash or Spam while Gmail won't open it, and how far it was read before, where the pass that
/// finds it open reads on from.
struct Closed {
    folder: Folder,
    mailbox: RemoteMailboxId,
    cursor: Option<Cursor>,
}

/// What changed in the account since `state`, as one change set: see the module's description.
pub(super) fn sync<D: Dial>(
    link: &mut Link<D>,
    places: &mut Places,
    state: &SyncState,
) -> Result<ChangeSet, ServerError> {
    let mut changes = ChangeSet::new(SyncScope::Account);
    let mut read = match state.progress.cursor.as_ref().map(AccountCursor::of) {
        // Read in words this session doesn't write: what the account holds is forgotten, and it
        // is read anew.
        Some(None) => {
            changes.reset = true;
            AccountCursor::default()
        }
        Some(Some(read)) => read,
        None => AccountCursor::default(),
    };
    read.see_labels(places.labels());
    let mut passes: Vec<(Folder, Pass)> = Vec::new();
    let mut closed = Vec::new();
    for (folder, mailbox) in places.folders() {
        let before = read.get(folder, &mailbox);
        let selected = match folder.open(link, &mailbox)? {
            Opening::Open(selected) => selected,
            Opening::Gone => continue,
            Opening::Closed => {
                closed.push(Closed { folder, cursor: before.cloned(), mailbox });
                continue;
            }
        };
        let read = before.filter(|cursor| cursor.validity == selected.uid_validity).cloned();
        passes.push((folder, Pass::begin(link, mailbox, selected, read, &state.known)?));
    }
    if !changes.reset {
        changes.vanished = stale(&passes, &closed, &state.known);
    }
    if let Some((folder, pass)) = passes.iter_mut().find(|(_, pass)| !pass.cursor.unlisted.is_empty()) {
        let batch = pass.cursor.take_batch(BATCH);
        link.select(&pass.mailbox, Choose::AsItWas)?;
        changes.upserts = list(link, places, *folder, &pass.mailbox, pass.selected.uid_validity, &batch)?;
    }
    let listed = passes.iter().all(|(_, pass)| pass.cursor.unlisted.is_empty());
    if listed {
        for (folder, pass) in &mut passes {
            // What the account held before a reset is forgotten: it is no more to be checked.
            if !changes.reset {
                recheck(link, places, &mut changes, *folder, pass, state)?;
            }
            pass.cursor.modseq.passed(pass.selected.highest_modseq);
        }
    }
    changes.vanished.sort_unstable();
    changes.reading = Reading::On { more: !listed };
    let cursor = AccountCursor { labels: read.labels, folders: folders_read(passes, closed) };
    changes.reached_end = cursor.reached_end();
    changes.cursor = Some(cursor.write());
    Ok(changes)
}

/// The newest batch of the account's mail older than `state` read it back to: from the first
/// folder that has older mail, read as it was. Read in words this session doesn't write, nothing
/// older is read: the next sync reads the account anew.
pub(super) fn older<D: Dial>(
    link: &mut Link<D>,
    places: &mut Places,
    state: &SyncState,
) -> Result<ChangeSet, ServerError> {
    let mut changes = ChangeSet::older(SyncScope::Account);
    let Some(mut read) = state.progress.cursor.as_ref().and_then(AccountCursor::of) else {
        return Ok(changes);
    };
    for (folder, mailbox) in places.folders() {
        let Some(index) = read.folders.iter().position(|each| each.folder == folder && each.mailbox == mailbox) else {
            continue;
        };
        let cursor = &mut read.folders[index].cursor;
        if cursor.reached_end() {
            continue;
        }
        let selected = link.select(&mailbox, Choose::AsItWas)?;
        // Read under UIDs that no longer hold: the next sync reads it anew.
        if selected.uid_validity != cursor.validity {
            continue;
        }
        let batch = older_batch(link, cursor)?;
        changes.upserts = list(link, places, folder, &mailbox, selected.uid_validity, &batch)?;
        changes.cursor = Some(read.write());
        break;
    }
    changes.reached_end = read.reached_end();
    Ok(changes)
}

/// The messages `references` names, read again, as one change set: each one Gmail has as an
/// upsert, each one it hasn't as vanished. A name this session never wrote, or of a folder
/// messages aren't read from, names nothing on the server. A folder they are that won't be chosen
/// refuses it all, as a message Gmail has and won't say what it is does: whether it holds them can't
/// be told.
pub(super) fn refetch<D: Dial>(
    link: &mut Link<D>,
    places: &mut Places,
    references: &[RemoteRef],
) -> Result<ChangeSet, ServerError> {
    let mut changes = ChangeSet::new(SyncScope::Account);
    let mut by_mailbox: BTreeMap<RemoteMailboxId, Vec<Name>> = BTreeMap::new();
    for reference in references {
        match Name::of(reference) {
            Some(name) => by_mailbox.entry(name.mailbox.clone()).or_default().push(name),
            None => changes.vanished.push(reference.clone()),
        }
    }
    for (mailbox, names) in by_mailbox {
        if let Some(folder) = places.folder(&mailbox)
            && let Some(selected) = link.open(&mailbox, Choose::Afresh)?
        {
            let validity = selected.uid_validity;
            let listed = list(link, places, folder, &mailbox, validity, &Name::uids(&names, validity))?;
            changes.vanished.extend(gone(link, validity, &names, &listed)?);
            changes.upserts.extend(listed);
        } else {
            changes.vanished.extend(names.iter().map(Name::reference));
        }
    }
    Ok(changes)
}

/// The messages `uids` names in `folder`, which is `mailbox` chosen under `validity`, as a list
/// shows them: each filed in the mailboxes its labels name, in Gmail's conversation.
pub(super) fn list<D: Dial>(
    link: &mut Link<D>,
    places: &mut Places,
    folder: Folder,
    mailbox: &RemoteMailboxId,
    validity: u32,
    uids: &[u32],
) -> Result<Vec<Header>, ServerError> {
    let listed = list_with(link, mailbox, validity, uids, GMAIL_ITEMS, Gmailed::of)?;
    places.learn(link, listed.iter().flat_map(|(_, gmailed)| &gmailed.labels))?;
    let headers = listed.into_iter().map(|(header, gmailed)| Header {
        mailboxes: places.filed(folder, &gmailed.labels),
        thread_hint: gmailed.thread.map(thread_hint),
        ..header
    });
    Ok(headers.collect())
}

/// Gmail's conversation `thread` as a message's hint: as Gmail's API writes its id, in hex.
pub(super) fn thread_hint(thread: u64) -> String {
    format!("{thread:x}")
}

/// The conversation a hint names, as [`thread_hint`] wrote it.
pub(super) fn thread_of(hint: &str) -> Option<u64> {
    u64::from_str_radix(hint, 16).ok()
}

/// Of the messages Ore holds (`known`), those named under no folder this pass reads, or under
/// a UIDVALIDITY that no longer holds: gone from Ore, to be read anew where they are. What became
/// of those of a `closed` folder can't be told, so they stay.
fn stale(passes: &[(Folder, Pass)], closed: &[Closed], known: &HashSet<RemoteRef>) -> Vec<RemoteRef> {
    let read = |name: &Name| {
        passes.iter().any(|(_, pass)| pass.numbers(name)) || closed.iter().any(|folder| folder.mailbox == name.mailbox)
    };
    known.iter().filter(|reference| Name::of(reference).is_none_or(|name| !read(&name))).cloned().collect()
}

/// Holds what `pass`'s `folder` has against what Ore holds of it, into `changes`: the messages gone,
/// those it has that Ore should have and lacks, and the flags and labels of the rest, those changed
/// since they were all read where Gmail says.
fn recheck<D: Dial>(
    link: &mut Link<D>,
    places: &mut Places,
    changes: &mut ChangeSet,
    folder: Folder,
    pass: &Pass,
    state: &SyncState,
) -> Result<(), ServerError> {
    let validity = pass.selected.uid_validity;
    let list = |link: &mut Link<D>, uids: &[u32]| list(link, places, folder, &pass.mailbox, validity, uids);
    let rechecked = pass.recheck(link, changes, state, "(UID FLAGS X-GM-LABELS)", list)?;
    places.learn(link, rechecked.fetched.iter().filter_map(Fetch::gmail_labels).flatten())?;
    for fetch in &rechecked.fetched {
        let (Some(uid), Some(flags)) = (fetch.uid(), fetch.flags()) else { continue };
        changes.flags.push((pass.named(uid), outline::flags(flags)));
        if let Some(labels) = fetch.gmail_labels() {
            changes.placements.push((pass.named(uid), places.filed(folder, labels)));
        }
    }
    Ok(())
}

/// How far each folder is read, to be written in the account's cursor: those of `passes` now, the
/// `closed` ones as they were.
fn folders_read(passes: Vec<(Folder, Pass)>, closed: Vec<Closed>) -> Vec<FolderRead> {
    let read = passes.into_iter().map(|(folder, pass)| (folder, pass.mailbox, Some(pass.cursor)));
    let folders = read.chain(closed.into_iter().map(|folder| (folder.folder, folder.mailbox, folder.cursor)));
    folders.filter_map(|(folder, mailbox, cursor)| Some(FolderRead { folder, mailbox, cursor: cursor? })).collect()
}

#[cfg(test)]
mod tests;
