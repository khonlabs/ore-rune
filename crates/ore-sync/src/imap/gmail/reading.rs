//! Reading a Gmail account over IMAP, as one scope: what changed in All Mail, Trash and Spam
//! since Ore last read them, messages read again, and older mail.
//!
//! Each folder is read as an IMAP session reads a mailbox (see [`super::super::reading`]), by the
//! UIDs its messages have there; a sync reads the next batch of the first folder with mail still
//! to list, and only once none has does it read what changed of what Ore holds: the messages gone,
//! and the flags and labels changed since the last pass. A folder read under another name or
//! UIDVALIDITY than now is read anew, the messages named under the old one gone from Ore. Each
//! message is listed with its labels, which file it in the account's mailboxes, and the
//! conversation Gmail puts it in (X-GM-THRID).

use std::collections::{BTreeMap, HashSet};

use ore_core::{ChangeSet, Flags, Header, Reading, RemoteMailboxId, RemoteRef, ServerError, SyncScope, SyncState};
use ore_imap::{Fetch, Selected, UidSet};

use super::super::link::{Choose, Dial, Link};
use super::super::names::{Cursor, Name};
use super::super::outline;
use super::super::reading::{BATCH, Reread, first_read, list_with, older_batch, recheck_held};
use super::cursor::{AccountCursor, FolderRead};
use super::places::{Folder, Places};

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

/// A folder as this pass reads it: chosen afresh, and how far it is read.
struct Pass {
    folder: Folder,
    mailbox: RemoteMailboxId,
    selected: Selected,
    cursor: Cursor,
}

/// What changed in the account since `state`, as one change set: see the module's description.
pub(super) fn sync<D: Dial>(
    link: &mut Link<D>,
    places: &mut Places,
    state: &SyncState,
) -> Result<ChangeSet, ServerError> {
    let mut changes = ChangeSet::new(SyncScope::Account);
    let read = match state.progress.cursor.as_ref().map(AccountCursor::of) {
        // Read in words this session doesn't write: what the account holds is forgotten, and it
        // is read anew.
        Some(None) => {
            changes.reset = true;
            AccountCursor::default()
        }
        Some(Some(read)) => read,
        None => AccountCursor::default(),
    };
    let mut passes = Vec::new();
    for (folder, mailbox) in places.folders() {
        let selected = link.select(&mailbox, Choose::Afresh)?;
        let cursor = match read.get(folder, &mailbox).filter(|cursor| cursor.validity == selected.uid_validity) {
            Some(cursor) => {
                let mut cursor = cursor.clone();
                let found =
                    link.run(|client| client.uid_search(&format!("UID {}", UidSet::starting_at(cursor.next))))?;
                cursor.take_new(&found.uids, selected.uid_next);
                cursor
            }
            None => first_read(link, &selected)?,
        };
        passes.push(Pass { folder, mailbox, selected, cursor });
    }
    if !changes.reset {
        changes.vanished = stale(&passes, &state.known);
    }
    if let Some(pass) = passes.iter_mut().find(|pass| !pass.cursor.unlisted.is_empty()) {
        let batch = pass.cursor.take_batch(BATCH);
        link.select(&pass.mailbox, Choose::AsItWas)?;
        changes.upserts = list(link, places, pass.folder, &pass.mailbox, pass.selected.uid_validity, &batch)?;
    }
    let listed = passes.iter().all(|pass| pass.cursor.unlisted.is_empty());
    if listed {
        for pass in &mut passes {
            // What the account held before a reset is forgotten: it is no more to be checked.
            if !changes.reset {
                recheck(link, places, &mut changes, pass, &state.known)?;
            }
            pass.cursor.modseq = pass.selected.highest_modseq;
        }
    }
    changes.vanished.sort_unstable();
    changes.reached_end = passes.iter().all(|pass| pass.cursor.reached_end());
    changes.reading = Reading::On { more: !listed };
    changes.cursor = Some(written(passes).write());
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
    changes.reached_end = read.folders.iter().all(|each| each.cursor.reached_end());
    Ok(changes)
}

/// The messages `references` names, read again, as one change set: each one Gmail has as an
/// upsert, each one it hasn't as vanished. A name this session never wrote, or of a folder
/// messages aren't read from, names nothing on the server.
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
        let validity = match places.folder(&mailbox) {
            Some(_) => match link.select(&mailbox, Choose::Afresh) {
                Ok(selected) => Some(selected.uid_validity),
                // A folder that can't be chosen holds none of them.
                Err(ServerError::Refused(_)) => None,
                Err(error) => return Err(error),
            },
            None => None,
        };
        let mut listed = Vec::new();
        if let (Some(validity), Some(folder)) = (validity, places.folder(&mailbox)) {
            let uids: Vec<u32> = names.iter().filter(|name| name.validity == validity).map(|name| name.uid).collect();
            listed = list(link, places, folder, &mailbox, validity, &uids)?;
        }
        let found: HashSet<&RemoteRef> = listed.iter().map(|header| &header.reference).collect();
        let gone = names.iter().map(Name::reference).filter(|reference| !found.contains(reference));
        changes.vanished.extend(gone);
        changes.upserts.extend(listed);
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
/// a UIDVALIDITY that no longer holds: gone from Ore, to be read anew where they are.
fn stale(passes: &[Pass], known: &HashSet<RemoteRef>) -> Vec<RemoteRef> {
    let read = |name: &Name| {
        passes.iter().any(|pass| pass.mailbox == name.mailbox && pass.selected.uid_validity == name.validity)
    };
    known.iter().filter(|reference| Name::of(reference).is_none_or(|name| !read(&name))).cloned().collect()
}

/// Reads what changed of what Ore holds in `pass`'s folder into `changes`: the messages gone,
/// and the flags and labels of the rest, those changed since the last pass where Gmail says.
fn recheck<D: Dial>(
    link: &mut Link<D>,
    places: &mut Places,
    changes: &mut ChangeSet,
    pass: &Pass,
    known: &HashSet<RemoteRef>,
) -> Result<(), ServerError> {
    let validity = pass.selected.uid_validity;
    let mut held: Vec<u32> = known
        .iter()
        .filter_map(Name::of)
        .filter(|name| name.mailbox == pass.mailbox && name.validity == validity)
        .map(|name| name.uid)
        .collect();
    link.select(&pass.mailbox, Choose::AsItWas)?;
    let reread = Reread::of(&pass.cursor, &pass.selected);
    let mut changed: Vec<Rechecked> = Vec::new();
    let gone = recheck_held(link, &mut held, "(UID FLAGS X-GM-LABELS)", reread, |fetch| {
        if let (Some(uid), Some(flags)) = (fetch.uid(), fetch.flags()) {
            let labels = fetch.gmail_labels().map(<[Vec<u8>]>::to_vec);
            changed.push(Rechecked { uid, flags: outline::flags(flags), labels });
        }
    })?;
    places.learn(link, changed.iter().filter_map(|message| message.labels.as_ref()).flatten())?;
    let named = |uid: u32| Name::new(&pass.mailbox, validity, uid).reference();
    for message in changed {
        changes.flags.push((named(message.uid), message.flags));
        if let Some(labels) = message.labels {
            changes.placements.push((named(message.uid), places.filed(pass.folder, &labels)));
        }
    }
    changes.vanished.extend(gone.into_iter().map(named));
    Ok(())
}

/// What a recheck read of one message Ore holds: its flags, and its labels where Gmail gave them.
struct Rechecked {
    uid: u32,
    flags: Flags,
    labels: Option<Vec<Vec<u8>>>,
}

/// How far each folder of `passes` is read, to be written in the account's cursor.
fn written(passes: Vec<Pass>) -> AccountCursor {
    let folders =
        passes.into_iter().map(|pass| FolderRead { folder: pass.folder, mailbox: pass.mailbox, cursor: pass.cursor });
    AccountCursor { folders: folders.collect() }
}

#[cfg(test)]
mod tests;
