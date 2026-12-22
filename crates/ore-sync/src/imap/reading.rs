//! Reading an IMAP server: what changed in a mailbox since Ore last read it, messages read again,
//! and a message whole.
//!
//! A mailbox read for the first time lists its newest messages. Each read after lists the mail
//! that came since, newest first, a batch at a time, and at the end of the pass reads what changed
//! of what Ore holds: the flags changed since the last pass (all of them on a server that keeps no
//! mod-sequences), and the messages gone. Older mail is read back a batch at a time, from below
//! the oldest UID read so far, when the person asks for it. A message is listed from its header
//! fields, its MIME tree and the start of the part its preview comes from, never its whole body.

use std::collections::{BTreeMap, HashMap, HashSet};

use ore_core::{ChangeSet, Header, Reading, RemoteMailboxId, RemoteRef, ServerError, SyncScope, SyncState, Timestamp};
use ore_imap::{Fetch, FetchItem, Selected, Structure, UidSet};
use ore_mime::headers::{Headers, Params};
use ore_mime::layout::{Layout, Outline};
use ore_mime::listing;
use ore_mime::message::HeaderSummary;
use ore_mime::transfer::TransferEncoding;

use super::folders;
use super::link::{Choose, Dial, Link};
use super::names::{Cursor, Name};
use super::outline;

/// How many of a mailbox's newest messages its first read lists: a list's worth several times
/// over. Older ones are read back when asked for.
const FIRST_READ: usize = 200;
/// How many messages one change set lists at most.
pub(super) const BATCH: usize = 50;
/// How many UIDs one command names at most, so that no command's line grows past what a server
/// reads.
const UIDS_PER_COMMAND: usize = 1_000;
/// How much of a text part a preview is read from: enough for a full preview in any script and
/// any transfer encoding; HTML more, for the markup before its first words.
const PREVIEW_TEXT: usize = 4 * 1024;
const PREVIEW_HTML: usize = 16 * 1024;
/// The header fields a message is listed from: who wrote it to whom, about what, in which
/// conversation, and how it was sent (through a list, to many, by a program), which its category
/// is guessed from.
const HEADER_FIELDS: &str = "FROM TO CC BCC REPLY-TO SUBJECT DATE MESSAGE-ID IN-REPLY-TO REFERENCES X-ORE-DRAFT-ID \
                             LIST-ID LIST-POST LIST-UNSUBSCRIBE PRECEDENCE AUTO-SUBMITTED";

/// What changed in `mailbox` since `state`, as one change set: see the module's description.
pub(super) fn sync<D: Dial>(
    link: &mut Link<D>,
    mailbox: &RemoteMailboxId,
    state: &SyncState,
) -> Result<ChangeSet, ServerError> {
    let selected = link.select(mailbox, Choose::Afresh)?;
    let mut changes = ChangeSet::new(SyncScope::Mailbox(mailbox.clone()));
    let read =
        state.progress.cursor.as_ref().map(|cursor| Cursor::of(cursor).filter(|c| c.validity == selected.uid_validity));
    let mut cursor = match read {
        Some(Some(mut cursor)) => {
            let found = link.run(|client| client.uid_search(&format!("UID {}", UidSet::starting_at(cursor.next))))?;
            cursor.take_new(&found.uids, selected.uid_next);
            cursor
        }
        // Read before, under UIDs that no longer hold or in words this session doesn't write:
        // what the scope holds is forgotten, and the mailbox read anew.
        Some(None) => {
            changes.reset = true;
            first_read(link, &selected)?
        }
        None => first_read(link, &selected)?,
    };
    let batch = cursor.take_batch(BATCH);
    changes.upserts = list(link, mailbox, selected.uid_validity, &batch)?;
    // What the scope held before a reset is forgotten: it is no more to be checked.
    if cursor.unlisted.is_empty() && !changes.reset {
        recheck(link, &mut changes, mailbox, &selected, &cursor, &state.known)?;
    }
    if cursor.unlisted.is_empty() {
        cursor.modseq = selected.highest_modseq;
    }
    changes.reached_end = cursor.reached_end();
    changes.reading = Reading::On { more: !cursor.unlisted.is_empty() };
    changes.cursor = Some(cursor.write());
    Ok(changes)
}

/// The newest batch of the mail in `mailbox` older than the oldest UID `state` read it back to.
/// Read under UIDs that no longer hold, or in words this session doesn't write, nothing
/// older is read: the next sync reads the mailbox anew.
pub(super) fn older<D: Dial>(
    link: &mut Link<D>,
    mailbox: &RemoteMailboxId,
    state: &SyncState,
) -> Result<ChangeSet, ServerError> {
    let selected = link.select(mailbox, Choose::AsItWas)?;
    let mut changes = ChangeSet::older(SyncScope::Mailbox(mailbox.clone()));
    let read = state.progress.cursor.as_ref().and_then(Cursor::of);
    let Some(mut cursor) = read.filter(|cursor| cursor.validity == selected.uid_validity) else {
        return Ok(changes);
    };
    if !cursor.reached_end() {
        let batch = older_batch(link, &mut cursor)?;
        changes.upserts = list(link, mailbox, selected.uid_validity, &batch)?;
        changes.cursor = Some(cursor.write());
    }
    changes.reached_end = cursor.reached_end();
    Ok(changes)
}

/// The newest batch of the chosen mailbox's mail older than the oldest UID `cursor` read back to,
/// with the cursor read back past it: to 1 once nothing is left below it.
pub(super) fn older_batch<D: Dial>(link: &mut Link<D>, cursor: &mut Cursor) -> Result<Vec<u32>, ServerError> {
    if cursor.reached_end() {
        return Ok(Vec::new());
    }
    let range = format!("UID 1:{}", cursor.oldest - 1);
    let mut below = link.run(|client| client.uid_search(&range))?.uids;
    below.retain(|&uid| uid < cursor.oldest);
    below.sort_unstable();
    below.dedup();
    let batch = below.split_off(below.len().saturating_sub(BATCH));
    cursor.oldest = match (below.is_empty(), batch.first()) {
        (false, Some(&oldest)) => oldest,
        _ => 1,
    };
    Ok(batch)
}

/// The mailbox read for the first time: its newest messages, to be listed, and how far back that
/// reads it. Its flags are read whole at the end of the pass.
pub(super) fn first_read<D: Dial>(link: &mut Link<D>, selected: &Selected) -> Result<Cursor, ServerError> {
    let mut older = link.run(|client| client.uid_search("ALL"))?.uids;
    older.sort_unstable();
    older.dedup();
    let newest = older.split_off(older.len().saturating_sub(FIRST_READ));
    let oldest = match (older.is_empty(), newest.first()) {
        (false, Some(&oldest)) => oldest,
        _ => 1,
    };
    let past_newest = newest.last().map_or(1, |uid| uid.saturating_add(1));
    let next = past_newest.max(selected.uid_next.unwrap_or(1));
    Ok(Cursor { validity: selected.uid_validity, next, modseq: None, oldest, unlisted: newest })
}

/// Reads what changed of what the scope holds (`known`) into `changes`: the messages gone from
/// the mailbox, and the flags of the rest, those changed since the cursor's mod-sequence where
/// the server keeps them.
fn recheck<D: Dial>(
    link: &mut Link<D>,
    changes: &mut ChangeSet,
    mailbox: &RemoteMailboxId,
    selected: &Selected,
    cursor: &Cursor,
    known: &HashSet<RemoteRef>,
) -> Result<(), ServerError> {
    let validity = selected.uid_validity;
    let mut held = Vec::new();
    for reference in known {
        match Name::of(reference) {
            Some(name) if name.mailbox == *mailbox && name.validity == validity => held.push(name.uid),
            // Named under another mailbox or UIDVALIDITY, it isn't this mailbox's now.
            _ => changes.vanished.push(reference.clone()),
        }
    }
    let reread = Reread::of(cursor, selected);
    let gone = recheck_held(link, &mut held, "(UID FLAGS)", reread, |fetch| {
        if let (Some(uid), Some(flags)) = (fetch.uid(), fetch.flags()) {
            changes.flags.push((Name::new(mailbox, validity, uid).reference(), outline::flags(flags)));
        }
    })?;
    changes.vanished.extend(gone.into_iter().map(|uid| Name::new(mailbox, validity, uid).reference()));
    changes.vanished.sort_unstable();
    Ok(())
}

/// Reads again the messages `held` names in the chosen mailbox: the UIDs of those gone from it,
/// and `items` of each of the rest that changed as `reread` says, to `changed`.
pub(super) fn recheck_held<D: Dial>(
    link: &mut Link<D>,
    held: &mut [u32],
    items: &str,
    reread: Reread,
    mut changed: impl FnMut(&Fetch),
) -> Result<Vec<u32>, ServerError> {
    held.sort_unstable();
    let mut gone = Vec::new();
    for chunk in held.chunks(UIDS_PER_COMMAND) {
        let set = UidSet::of(chunk.iter().copied());
        let present: HashSet<u32> =
            link.run(|client| client.uid_search(&format!("UID {set}")))?.uids.into_iter().collect();
        gone.extend(chunk.iter().copied().filter(|uid| !present.contains(uid)));
        let since = match reread {
            Reread::Nothing => continue,
            Reread::ChangedSince(since) => Some(since),
            Reread::All => None,
        };
        for fetch in link.run(|client| client.uid_fetch(&set, items, since))? {
            if fetch.uid().is_some_and(|uid| present.contains(&uid)) {
                changed(&fetch);
            }
        }
    }
    Ok(gone)
}

/// What the end of a pass reads again of the messages a mailbox holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Reread {
    /// Nothing: nothing changed in the mailbox since the last pass (CONDSTORE).
    Nothing,
    /// What changed since this mod-sequence (CONDSTORE).
    ChangedSince(u64),
    /// All of it: the server keeps no mod-sequences, or none were read yet.
    All,
}

impl Reread {
    /// What to read again of a mailbox `selected` now, last read as far as `cursor`.
    pub(super) fn of(cursor: &Cursor, selected: &Selected) -> Self {
        match (cursor.modseq, selected.highest_modseq) {
            (Some(since), Some(now)) if since >= now => Self::Nothing,
            (Some(since), Some(_)) => Self::ChangedSince(since),
            _ => Self::All,
        }
    }
}

/// The messages `references` names, read again: for each mailbox, a change set with each one the
/// server has as an upsert and each one it hasn't as vanished. A name this session never wrote
/// names nothing on the server. A mailbox it lists and won't have chosen refuses it all: whether it
/// holds them can't be told.
pub(super) fn refetch<D: Dial>(link: &mut Link<D>, references: &[RemoteRef]) -> Result<Vec<ChangeSet>, ServerError> {
    let mut by_mailbox: BTreeMap<RemoteMailboxId, Vec<Name>> = BTreeMap::new();
    let mut unnamed = ChangeSet::new(SyncScope::Account);
    for reference in references {
        match Name::of(reference) {
            Some(name) => by_mailbox.entry(name.mailbox.clone()).or_default().push(name),
            None => unnamed.vanished.push(reference.clone()),
        }
    }
    let mut sets = Vec::new();
    for (mailbox, names) in by_mailbox {
        let mut changes = ChangeSet::new(SyncScope::Mailbox(mailbox.clone()));
        let validity = match link.select(&mailbox, Choose::Afresh) {
            Ok(selected) => Some(selected.uid_validity),
            // A mailbox that is gone holds none of them.
            Err(ServerError::Refused(_)) if !is_listed(link, &mailbox)? => None,
            Err(error) => return Err(error),
        };
        let uids: Vec<u32> = names.iter().filter(|name| Some(name.validity) == validity).map(|name| name.uid).collect();
        if let Some(validity) = validity {
            changes.upserts = list(link, &mailbox, validity, &uids)?;
        }
        let listed: HashSet<&RemoteRef> = changes.upserts.iter().map(|header| &header.reference).collect();
        let vanished: Vec<RemoteRef> =
            names.iter().map(Name::reference).filter(|reference| !listed.contains(reference)).collect();
        changes.vanished = vanished;
        sets.push(changes);
    }
    if !unnamed.vanished.is_empty() {
        sets.push(unnamed);
    }
    Ok(sets)
}

/// Whether the server lists `mailbox` now.
fn is_listed<D: Dial>(link: &mut Link<D>, mailbox: &RemoteMailboxId) -> Result<bool, ServerError> {
    let listed = folders::mailboxes(link.run(|client| client.list())?)?;
    Ok(listed.iter().any(|listed| listed.id == *mailbox))
}

/// The whole of the message `reference` names, as its RFC 5322 source.
pub(super) fn source<D: Dial>(link: &mut Link<D>, reference: &RemoteRef) -> Result<Vec<u8>, ServerError> {
    let gone = || ServerError::Refused("The server no longer has that message.".to_owned());
    let name = Name::of(reference).ok_or_else(gone)?;
    let selected = match link.select(&name.mailbox, Choose::AsItWas) {
        Err(ServerError::Refused(_)) => return Err(gone()),
        selected => selected?,
    };
    if selected.uid_validity != name.validity {
        return Err(gone());
    }
    let fetched = link.run(|client| client.uid_fetch(&UidSet::of([name.uid]), "(UID BODY.PEEK[])", None))?;
    fetched.iter().find_map(|fetch| fetch.body("")).map(<[u8]>::to_vec).ok_or_else(gone)
}

/// The messages `uids` names in `mailbox`, chosen under `validity`, as a list shows them, filed
/// there: those the server still has.
pub(super) fn list<D: Dial>(
    link: &mut Link<D>,
    mailbox: &RemoteMailboxId,
    validity: u32,
    uids: &[u32],
) -> Result<Vec<Header>, ServerError> {
    let listed = list_with(link, mailbox, validity, uids, "", |_| ())?;
    Ok(listed.into_iter().map(|(header, ())| Header { mailboxes: vec![mailbox.clone()], ..header }).collect())
}

/// The messages `uids` names in `mailbox`, chosen under `validity`, as a list shows them, filed
/// nowhere yet, each with what `read` makes of the `extra` items fetched with it (` X-GM-LABELS`):
/// those the server still has.
pub(super) fn list_with<D: Dial, T>(
    link: &mut Link<D>,
    mailbox: &RemoteMailboxId,
    validity: u32,
    uids: &[u32],
    extra: &str,
    read: impl Fn(&Fetch) -> T,
) -> Result<Vec<(Header, T)>, ServerError> {
    if uids.is_empty() {
        return Ok(Vec::new());
    }
    let set = UidSet::of(uids.iter().copied());
    let items =
        format!("(UID FLAGS INTERNALDATE RFC822.SIZE BODYSTRUCTURE{extra} BODY.PEEK[HEADER.FIELDS ({HEADER_FIELDS})])");
    let fetched = link.run(|client| client.uid_fetch(&set, &items, None))?;
    let found: Vec<Found<'_>> = fetched.iter().filter_map(Found::of).collect();
    let mut previews = previews(link, &found)?;
    let headers = found.into_iter().map(|found| {
        let preview = previews.remove(&found.uid).unwrap_or_default();
        let reference = Name::new(mailbox, validity, found.uid).reference();
        let listed = listing::listed(found.header, &found.outline, preview, reference, found.received);
        let flags = outline::flags(found.fetch.flags().unwrap_or_default());
        (Header { mailboxes: Vec::new(), flags, size: found.fetch.size(), ..listed }, read(found.fetch))
    });
    Ok(headers.collect())
}

/// The header block a FETCH of header fields gave, however the server wrote the section's name.
pub(super) fn header_block(fetch: &Fetch) -> Option<&[u8]> {
    fetch.items.iter().rev().find_map(|item| match item {
        FetchItem::Body { section, data: Some(data) } if section.to_ascii_uppercase().starts_with("HEADER") => {
            Some(data.as_slice())
        }
        _ => None,
    })
}

/// A message a FETCH listed, with what its list row is made from.
struct Found<'f> {
    fetch: &'f Fetch,
    uid: u32,
    header: &'f [u8],
    outline: Outline,
    received: Timestamp,
    preview: Option<PreviewPart>,
}

/// The part a message's preview is read from, and how to read it.
struct PreviewPart {
    section: String,
    encoding: TransferEncoding,
    charset: Option<String>,
    html: bool,
}

impl<'f> Found<'f> {
    /// The message `fetch` describes, when it says all a row needs. It came when the server took
    /// it in (INTERNALDATE), or when it says it was sent.
    fn of(fetch: &'f Fetch) -> Option<Self> {
        let uid = fetch.uid()?;
        let header = header_block(fetch)?;
        let structure = fetch.structure()?;
        let received = fetch.internal_date().or_else(|| HeaderSummary::new(&Headers::parse(header)).date)?;
        let outline = outline::outline(structure);
        let preview = Layout::new(&outline).preview_part().and_then(|leaf| preview_part(structure, &leaf.part_id));
        Some(Self { fetch, uid, header, outline, received, preview })
    }
}

fn preview_part(structure: &Structure, part_id: &str) -> Option<PreviewPart> {
    let single = outline::part(structure, part_id)?;
    let content_type = Params::from_attributes(single.mime_type.clone(), single.params.clone());
    Some(PreviewPart {
        section: part_id.to_owned(),
        encoding: outline::encoding(single),
        charset: content_type.get("charset").map(str::to_owned),
        html: single.mime_type == "text/html",
    })
}

/// The preview of each of `found` that has a part to read one from, by UID: the start of each
/// part read in one command for all the messages whose part has the same place.
fn previews<D: Dial>(link: &mut Link<D>, found: &[Found<'_>]) -> Result<HashMap<u32, String>, ServerError> {
    let mut by_section: BTreeMap<(&str, usize), Vec<(u32, &PreviewPart)>> = BTreeMap::new();
    for message in found {
        if let Some(part) = &message.preview {
            let length = if part.html { PREVIEW_HTML } else { PREVIEW_TEXT };
            by_section.entry((&part.section, length)).or_default().push((message.uid, part));
        }
    }
    let mut previews = HashMap::new();
    for ((section, length), parts) in by_section {
        let set = UidSet::of(parts.iter().map(|(uid, _)| *uid));
        let fetched =
            link.run(|client| client.uid_fetch(&set, &format!("(UID BODY.PEEK[{section}]<0.{length}>)"), None))?;
        let starts: HashMap<u32, &[u8]> =
            fetched.iter().filter_map(|fetch| Some((fetch.uid()?, fetch.body(section)?))).collect();
        for (uid, part) in parts {
            if let Some(start) = starts.get(&uid) {
                let preview = listing::preview(start, part.encoding, part.charset.as_deref(), part.html);
                previews.insert(uid, preview);
            }
        }
    }
    Ok(previews)
}

#[cfg(test)]
mod tests;
