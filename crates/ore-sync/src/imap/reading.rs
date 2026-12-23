//! Reading an IMAP server: what changed in a mailbox since Ore last read it, messages read again,
//! and a message whole.
//!
//! A mailbox read for the first time lists its newest messages. Each read after lists the mail
//! that came since, newest first, a batch at a time. The end of the pass holds what the mailbox
//! has against what Ore holds of it: the messages gone go, those Ore should have and lacks are
//! listed, and the flags changed since the pass before the last are read (all of them on a server
//! that keeps no mod-sequences). Older mail is read back a batch at a time, from below the oldest
//! UID read so far, when the person asks for it. A message marked to be deleted (`\\Deleted`), as
//! clients leave one they deleted until they expunge the mailbox, is as good as gone: it comes back
//! if it is unmarked.
//!
//! A message is listed from its header fields, its MIME tree and the start of the part its preview
//! comes from, never its whole body. What the server won't say of one, or says in words Ore can't
//! read, costs that message its preview, its files' names or its date, and the others nothing.

use std::collections::{BTreeMap, HashMap, HashSet};

use ore_core::{
    Attachments, ChangeSet, Header, Progress, Reading, RemoteMailboxId, RemoteRef, ServerError, SyncScope, SyncState,
    Timestamp,
};
use ore_imap::{Fetch, FetchItem, Selected, Structure, UidSet};
use ore_mime::headers::{Headers, Params};
use ore_mime::layout::{Layout, Outline};
use ore_mime::listing;
use ore_mime::message::HeaderSummary;
use ore_mime::transfer::TransferEncoding;

use super::link::{Choose, Dial, Link};
use super::names::{Cursor, ModSeqs, Name};
use super::outline;

/// How many of a mailbox's newest messages its first read lists: a list's worth several times
/// over. Older ones are read back when asked for.
const FIRST_READ: usize = 200;
/// How many messages one change set lists at most.
pub(super) const BATCH: usize = 50;
/// How much of a text part a preview is read from: enough for a full preview in any script and
/// any transfer encoding; HTML more, for the markup before its first words.
const PREVIEW_TEXT: usize = 4 * 1024;
const PREVIEW_HTML: usize = 16 * 1024;
/// The header fields a message is listed from: who wrote it to whom, about what, in which
/// conversation, and how it was sent (through a list, to many, by a program), which its category
/// is guessed from.
const HEADER_FIELDS: &str = "FROM TO CC BCC REPLY-TO SUBJECT DATE MESSAGE-ID X-GOOGLE-ORIGINAL-MESSAGE-ID \
                             IN-REPLY-TO REFERENCES X-ORE-DRAFT-ID LIST-ID LIST-POST LIST-UNSUBSCRIBE PRECEDENCE \
                             AUTO-SUBMITTED";

/// What changed in `mailbox` since `state`, as one change set: see the module's description.
pub(super) fn sync<D: Dial>(
    link: &mut Link<D>,
    mailbox: &RemoteMailboxId,
    state: &SyncState,
) -> Result<ChangeSet, ServerError> {
    let mut changes = ChangeSet::new(SyncScope::Mailbox(mailbox.clone()));
    // Yet to be made, it has no mail. Deleted since the mailboxes were listed, listing them again
    // takes it and its mail away.
    let Some(selected) = link.open(mailbox, Choose::Afresh)? else { return Ok(changes) };
    let read =
        state.progress.cursor.as_ref().map(|cursor| Cursor::of(cursor).filter(|c| c.validity == selected.uid_validity));
    let mut cursor = match read {
        Some(Some(mut cursor)) => {
            let found = link.run(|client| client.uid_search(&format!("UID {}", UidSet::starting_at(cursor.next))))?;
            cursor.take_new(&found.uids);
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
        recheck(link, &mut changes, mailbox, &selected, &cursor, state)?;
    }
    if cursor.unlisted.is_empty() {
        cursor.modseq.passed(selected.highest_modseq);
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
    let range = format!("UID 1:{} UNDELETED", cursor.oldest - 1);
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
    let mut older = link.run(|client| client.uid_search("UNDELETED"))?.uids;
    older.sort_unstable();
    older.dedup();
    let newest = older.split_off(older.len().saturating_sub(FIRST_READ));
    let oldest = match (older.is_empty(), newest.first()) {
        (false, Some(&oldest)) => oldest,
        _ => 1,
    };
    let next = newest.last().map_or(1, |uid| uid.saturating_add(1));
    Ok(Cursor { validity: selected.uid_validity, next, modseq: ModSeqs::default(), oldest, unlisted: newest })
}

/// Holds what the mailbox has against what the scope holds, into `changes`: the messages gone from
/// the mailbox, those it has that Ore should have and lacks, and the flags of the rest, those
/// changed since the cursor read them all where the server keeps mod-sequences.
fn recheck<D: Dial>(
    link: &mut Link<D>,
    changes: &mut ChangeSet,
    mailbox: &RemoteMailboxId,
    selected: &Selected,
    cursor: &Cursor,
    state: &SyncState,
) -> Result<(), ServerError> {
    let validity = selected.uid_validity;
    let named = |uid: u32| Name::new(mailbox, validity, uid).reference();
    let mut held = Vec::new();
    for reference in &state.known {
        match Name::of(reference) {
            Some(name) if name.mailbox == *mailbox && name.validity == validity => held.push(name.uid),
            // Named under another mailbox or UIDVALIDITY, it isn't this mailbox's now.
            _ => changes.vanished.push(reference.clone()),
        }
    }
    let listed: HashSet<RemoteRef> = changes.upserts.iter().map(|header| header.reference.clone()).collect();
    let compared = compare(link, held, cursor.oldest, |uid| {
        let reference = named(uid);
        state.lacks(&reference) && !listed.contains(&reference)
    })?;
    changes.vanished.extend(compared.gone.into_iter().map(named));
    changes.vanished.sort_unstable();
    let missing = list(link, mailbox, validity, &compared.missing);
    add_missing(changes, missing, &state.progress)?;
    for fetch in Reread::of(cursor, selected).fetch(link, &compared.there, "(UID FLAGS)")? {
        if let (Some(uid), Some(flags)) = (fetch.uid(), fetch.flags()) {
            changes.flags.push((named(uid), outline::flags(flags)));
        }
    }
    Ok(())
}

/// What the chosen mailbox has against what Ore holds of it.
pub(super) struct Compared {
    /// The messages of Ore's it has still.
    pub there: UidSet,
    /// Those gone from it.
    pub gone: Vec<u32>,
    /// The newest batch of those it has that Ore lacks, though it was read past them.
    pub missing: Vec<u32>,
}

/// Holds what the chosen mailbox has against `held`, the UIDs Ore holds of it. It was read back to
/// `oldest`, and past a message of those since when the server didn't show it yet, wouldn't say what
/// it is, or had it marked to be deleted then: of those Ore `lacks`, more than a batch waits for the
/// passes after.
pub(super) fn compare<D: Dial>(
    link: &mut Link<D>,
    held: Vec<u32>,
    oldest: u32,
    lacks: impl Fn(u32) -> bool,
) -> Result<Compared, ServerError> {
    let older = UidSet::of(held.iter().copied().filter(|&uid| uid < oldest));
    let present = matching(link, &older.and_from(oldest), "UNDELETED")?;
    let (there, gone): (Vec<u32>, Vec<u32>) = held.into_iter().partition(|uid| present.contains(uid));
    let mut missing: Vec<u32> = present.into_iter().filter(|&uid| lacks(uid)).collect();
    missing.sort_unstable();
    let missing = missing.split_off(missing.len().saturating_sub(BATCH));
    Ok(Compared { there: UidSet::of(there), gone, missing })
}

/// Adds the messages `compare` found `missing`, listed, to `changes`. There already as the mailbox
/// was read past them, they didn't come as those listed beside them did, whose UIDs are new: of them
/// came only those received since the scope was first read up to the present.
pub(super) fn add_missing(
    changes: &mut ChangeSet,
    missing: Result<Vec<Header>, ServerError>,
    progress: &Progress,
) -> Result<(), ServerError> {
    let missing = match missing {
        // Read past for the same reason, most likely: the rest of the pass is none the worse.
        Err(ServerError::Refused(_)) => return Ok(()),
        missing => missing?,
    };
    if missing.is_empty() {
        return Ok(());
    }
    let of = |header: &Header| header.reference.clone();
    let came = changes.came.get_or_insert_with(|| changes.upserts.iter().map(of).collect());
    came.extend(missing.iter().filter(|header| progress.is_new(header.received)).map(of));
    changes.upserts.extend(missing);
    Ok(())
}

/// Those of `asked`, names of the mailbox chosen under `validity`, that it no longer has, `listed`
/// being those it said what they are. One it has and didn't say it of refuses them all: not said, it
/// isn't gone.
pub(super) fn gone<D: Dial>(
    link: &mut Link<D>,
    validity: u32,
    asked: &[Name],
    listed: &[Header],
) -> Result<Vec<RemoteRef>, ServerError> {
    let listed: HashSet<&RemoteRef> = listed.iter().map(|header| &header.reference).collect();
    let unlisted: Vec<(&Name, RemoteRef)> =
        asked.iter().map(|name| (name, name.reference())).filter(|(_, name)| !listed.contains(name)).collect();
    let unsaid = UidSet::of(unlisted.iter().filter(|(name, _)| name.validity == validity).map(|(name, _)| name.uid));
    if !matching(link, &unsaid, "UNDELETED")?.is_empty() {
        return Err(ServerError::Refused("The server won’t say what a message it has is.".to_owned()));
    }
    Ok(unlisted.into_iter().map(|(_, reference)| reference).collect())
}

/// Those of `uids` the chosen mailbox has that `criteria`, Ore's own words, match.
pub(super) fn matching<D: Dial>(
    link: &mut Link<D>,
    uids: &UidSet,
    criteria: &str,
) -> Result<HashSet<u32>, ServerError> {
    let mut matching = HashSet::new();
    for set in uids.per_command() {
        let found = link.run(|client| client.uid_search(&format!("UID {set} {criteria}")))?.uids;
        matching.extend(found.into_iter().filter(|&uid| set.contains(uid)));
    }
    Ok(matching)
}

/// What the end of a pass reads again of the messages a mailbox holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Reread {
    /// Nothing: nothing changed in the mailbox since every change was read (CONDSTORE).
    Nothing,
    /// What changed since this mod-sequence (CONDSTORE).
    ChangedSince(u64),
    /// All of it: the server keeps no mod-sequences, or none were read yet.
    All,
}

impl Reread {
    /// What to read again of a mailbox `selected` now, last read as far as `cursor`.
    pub(super) fn of(cursor: &Cursor, selected: &Selected) -> Self {
        let ModSeqs { read, said } = cursor.modseq;
        match (read, selected.highest_modseq) {
            // One that went back, as on a server put back from a backup, counts anew: what it had
            // changed before says nothing of what it has now.
            (_, Some(now)) if read.max(said) > Some(now) => Self::All,
            (Some(since), Some(now)) if since == now => Self::Nothing,
            (Some(since), Some(_)) => Self::ChangedSince(since),
            _ => Self::All,
        }
    }

    /// `items` of each of the messages `uids` names in the chosen mailbox that is to be read again.
    pub(super) fn fetch<D: Dial>(
        self,
        link: &mut Link<D>,
        uids: &UidSet,
        items: &str,
    ) -> Result<Vec<Fetch>, ServerError> {
        let since = match self {
            Self::Nothing => return Ok(Vec::new()),
            Self::ChangedSince(since) => Some(since),
            Self::All => None,
        };
        link.run(|client| client.uid_fetch(uids, items, since))
    }
}

/// The messages `references` names, read again: for each mailbox, a change set with each one the
/// server has as an upsert and each one it hasn't as vanished. A name this session never wrote
/// names nothing on the server. A mailbox it lists and won't have chosen refuses it all, as a message
/// it has and won't say what it is does: whether it holds them can't be told.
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
        if let Some(selected) = link.open(&mailbox, Choose::Afresh)? {
            let validity = selected.uid_validity;
            changes.upserts = list(link, &mailbox, validity, &Name::uids(&names, validity))?;
            changes.vanished = gone(link, validity, &names, &changes.upserts)?;
        } else {
            changes.vanished = names.iter().map(Name::reference).collect();
        }
        sets.push(changes);
    }
    if !unnamed.vanished.is_empty() {
        sets.push(unnamed);
    }
    Ok(sets)
}

/// The whole of the message `reference` names, as its RFC 5322 source.
pub(super) fn source<D: Dial>(link: &mut Link<D>, reference: &RemoteRef) -> Result<Vec<u8>, ServerError> {
    let gone = || ServerError::Refused("The server no longer has that message.".to_owned());
    let name = Name::of(reference).ok_or_else(gone)?;
    let selected = link.open(&name.mailbox, Choose::AsItWas)?.ok_or_else(gone)?;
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
/// those the server still has, and hasn't marked to be deleted.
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
    let fetched = described(link, uids, extra)?;
    let found: Vec<Found<'_>> =
        fetched.iter().filter(|fetch| !outline::is_deleted(fetch)).filter_map(Found::of).collect();
    let mut previews = previews(link, &found)?;
    let headers = found.into_iter().map(|found| {
        let preview = previews.remove(&found.uid).unwrap_or_default();
        let reference = Name::new(mailbox, validity, found.uid).reference();
        let listed = found.listed(preview, reference);
        let flags = outline::flags(found.fetch.flags().unwrap_or_default());
        (Header { mailboxes: Vec::new(), flags, size: found.fetch.size(), ..listed }, read(found.fetch))
    });
    Ok(headers.collect())
}

/// What the server says of each message `uids` names that a list row is made from, with the `extra`
/// items. One whose MIME tree Ore can't read has the rest of its answer lost behind it, and may not
/// even be named: each message not read is asked about again without its tree.
fn described<D: Dial>(link: &mut Link<D>, uids: &[u32], extra: &str) -> Result<Vec<Fetch>, ServerError> {
    let items = |structure: &str, field: &str| {
        format!(
            "(UID FLAGS INTERNALDATE RFC822.SIZE{structure}{extra} BODY.PEEK[HEADER.FIELDS ({HEADER_FIELDS}{field})])"
        )
    };
    let set = UidSet::of(uids.iter().copied());
    let mut fetched = fetch_each(link, &set, &items(" BODYSTRUCTURE", ""))?;
    let asked = fetched.len();
    fetched.retain(|fetch| !fetch.is_cut_short());
    if fetched.len() < asked {
        let read: HashSet<u32> = fetched.iter().filter_map(Fetch::uid).collect();
        let unread = UidSet::of(set.uids().filter(|uid| !read.contains(uid)));
        // The type its header gives stands in for the tree: whether it carries files.
        fetched.extend(fetch_each(link, &unread, &items("", " CONTENT-TYPE"))?);
    }
    Ok(fetched)
}

/// `items` of each message `uids` names that the server will say them of. A server that can't read
/// one message refuses the whole command: the messages are asked about in halves then, down to the
/// one it refuses, which is left out. Where it refuses each of several, it is the mailbox it can't
/// read, and all of it is refused.
fn fetch_each<D: Dial>(link: &mut Link<D>, uids: &UidSet, items: &str) -> Result<Vec<Fetch>, ServerError> {
    let asked: Vec<u32> = uids.uids().collect();
    let several = asked.len() > 1;
    let mut fetched = Vec::new();
    let (mut answered, mut refusal) = (false, None);
    let mut sets = vec![asked];
    while let Some(mut set) = sets.pop() {
        match link.run(|client| client.uid_fetch(&UidSet::of(set.iter().copied()), items, None)) {
            Ok(said) => {
                answered = true;
                fetched.extend(said);
            }
            Err(ServerError::Refused(why)) => {
                refusal = Some(ServerError::Refused(why));
                if set.len() > 1 {
                    let newer = set.split_off(set.len() / 2);
                    sets.extend([newer, set]);
                }
            }
            Err(error) => return Err(error),
        }
    }
    match refusal {
        Some(refusal) if several && !answered => Err(refusal),
        _ => Ok(fetched),
    }
}

/// The header block a FETCH of header fields gave, however the server wrote the section's name:
/// empty where it has none to give (NIL).
pub(super) fn header_block(fetch: &Fetch) -> Option<&[u8]> {
    fetch.items.iter().rev().find_map(|item| match item {
        FetchItem::Body { section, data } if section.to_ascii_uppercase().starts_with("HEADER") => {
            Some(data.as_deref().unwrap_or_default())
        }
        _ => None,
    })
}

/// A message a FETCH listed, with what its list row is made from.
struct Found<'f> {
    fetch: &'f Fetch,
    uid: u32,
    header: &'f [u8],
    /// Its MIME tree; none when the server described it in words Ore can't read.
    outline: Option<Outline>,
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
    /// The message `fetch` describes: none for an answer about flags alone. It came when the
    /// server took it in (INTERNALDATE), or when it says it was sent; one no one dates came before
    /// any other.
    fn of(fetch: &'f Fetch) -> Option<Self> {
        let uid = fetch.uid()?;
        let header = header_block(fetch)?;
        let sent = || HeaderSummary::new(&Headers::parse(header)).date;
        let received = fetch.internal_date().or_else(sent).unwrap_or(Timestamp::UNIX_EPOCH);
        let structure = fetch.structure();
        let outline = structure.map(outline::outline);
        let preview = structure.zip(outline.as_ref()).and_then(|(structure, outline)| {
            Layout::new(outline).preview_part().and_then(|leaf| preview_part(structure, &leaf.part_id))
        });
        Some(Self { fetch, uid, header, outline, received, preview })
    }

    /// The message as a list shows it, `reference` its name and `preview` the start of what it says.
    /// Without its MIME tree its files are unlisted until it is read whole.
    fn listed(&self, preview: String, reference: RemoteRef) -> Header {
        if let Some(outline) = &self.outline {
            return listing::listed(self.header, outline, preview, reference, self.received);
        }
        let nothing = Outline::Multipart { subtype: "mixed".to_owned(), start: None, parts: Vec::new() };
        let files = HeaderSummary::new(&Headers::parse(self.header)).likely_has_attachments;
        Header {
            attachments: Attachments::Unlisted { files },
            ..listing::listed(self.header, &nothing, preview, reference, self.received)
        }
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
/// part read in one command for all the messages whose part has the same place. Those the server
/// won't read are listed without one.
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
        let fetched = match fetch_each(link, &set, &format!("(UID BODY.PEEK[{section}]<0.{length}>)")) {
            Err(ServerError::Refused(_)) => continue,
            fetched => fetched?,
        };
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
