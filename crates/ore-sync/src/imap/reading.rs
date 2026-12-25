//! Reading an IMAP server: what changed in a mailbox since Ore last read it, messages read again,
//! and a message whole.
//!
//! A mailbox read for the first time lists its newest messages. Each read after lists the mail
//! that came since, newest first, a batch at a time. The end of the pass holds what the mailbox
//! has against what Ore holds of it: the messages gone go, those Ore should have and lacks are
//! listed, and the flags changed since the pass before the last are read (all of them on a server
//! that keeps no mod-sequences). A mailbox nothing changed in is passed over ([`Settled`]). Older
//! mail is read back a batch at a time, from below the oldest UID read so far, when the person asks
//! for it. A message marked to be deleted (`\\Deleted`), as clients leave one they deleted until
//! they expunge the mailbox, is as good as gone: it comes back if it is unmarked.
//!
//! A message is listed from its header fields, its MIME tree and the start of the part its preview
//! comes from, never its whole body. What the server won't say of one, or says in words Ore can't
//! read, costs that message its preview, its files' names or its date, and the others nothing.

use std::collections::{BTreeMap, HashMap, HashSet};

use ore_core::{
    Attachments, ChangeSet, Header, Reading, RemoteMailboxId, RemoteRef, ServerError, SyncScope, SyncState, Timestamp,
};
use ore_imap::{Fetch, FetchItem, Structure, UidSet};
use ore_mime::headers::Headers;
use ore_mime::layout::{Layout, Outline};
use ore_mime::listing;
use ore_mime::message::HeaderSummary;
use ore_mime::transfer::TransferEncoding;

use super::link::{Choose, Dial, Link};
use super::names::{Cursor, Name, by_mailbox};
use super::outline;
use super::pass::{Pass, Settled};

/// How many messages one change set lists at most.
pub(super) const BATCH: usize = 50;
/// How many UIDs below the oldest read so far older mail is looked for among before all of them are:
/// naming what a mailbox of a hundred thousand messages has takes most of a megabyte, and a batch is
/// near more often than not.
const NEAR: u32 = 1_000;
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
    settled: &mut Settled,
    mailbox: &RemoteMailboxId,
    state: &SyncState,
) -> Result<ChangeSet, ServerError> {
    let mut changes = ChangeSet::new(SyncScope::Mailbox(mailbox.clone()));
    let Some(selected) = link.open(mailbox, Choose::Afresh)? else {
        // Yet to be made, or deleted elsewhere: it has no mail.
        let vanished = state.known.iter().cloned().collect();
        return Ok(ChangeSet { vanished, is_through: true, ..changes });
    };
    let before = state.progress.cursor.as_ref();
    if settled.passes_over(mailbox, &selected, state) {
        return Ok(ChangeSet { cursor: before.cloned(), ..changes });
    }
    let validity = selected.uid_validity;
    let holds = |known| Name::of(known).is_some_and(|name| name.is_in(mailbox, validity));
    let names_hold = state.known.iter().all(holds);
    let read = before.and_then(Cursor::of).filter(|cursor| cursor.validity == validity && names_hold);
    // Read before, under UIDs that no longer hold or in words this session doesn't write: what the
    // scope holds has other names, which reading the mailbox anew finds.
    changes.reset = read.is_none() && (before.is_some() || !names_hold);
    let sought = state.sought + if changes.reset { state.known.iter().count() } else { 0 };
    let mut pass = Pass::begin(link, mailbox.clone(), selected, read, &state.known, sought)?;
    let batch = pass.cursor.take_batch(BATCH);
    changes.upserts = list(link, mailbox, validity, &batch)?;
    let mut is_settled = false;
    if pass.cursor.unlisted.is_empty() {
        if changes.reset {
            changes.is_through = pass.is_said(link, &changes, &batch)?;
        } else {
            pass.check(link)?;
            is_settled = recheck(link, &mut changes, &pass, state)?;
        }
        pass.cursor.modseq.passed(pass.selected.highest_modseq);
    }
    changes.reached_end = pass.cursor.reached_end();
    changes.reading = Reading::On { more: !pass.cursor.unlisted.is_empty() };
    changes.cursor = Some(pass.cursor.write());
    if is_settled {
        settled.add(pass);
    }
    Ok(changes)
}

/// Holds what `pass`'s mailbox has against what the scope holds, into `changes`: the messages gone
/// from it, those it has that Ore should have and lacks, and the flags of the rest. Whether that
/// leaves nothing to read of it.
fn recheck<D: Dial>(
    link: &mut Link<D>,
    changes: &mut ChangeSet,
    pass: &Pass,
    state: &SyncState,
) -> Result<bool, ServerError> {
    let validity = pass.selected.uid_validity;
    let list = |link: &mut Link<D>, uids: &[u32]| list(link, &pass.mailbox, validity, uids);
    let rechecked = pass.recheck(link, changes, state, "(UID FLAGS)", list)?;
    for fetch in &rechecked.fetched {
        if let (Some(uid), Some(flags)) = (fetch.uid(), fetch.flags()) {
            changes.flags.push((pass.named(uid), outline::flags(flags)));
        }
    }
    changes.is_through = rechecked.is_through;
    changes.vanished.sort_unstable();
    Ok(rechecked.is_settled)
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
    let last = cursor.oldest - 1;
    let mut below = Vec::new();
    for first in [last.saturating_sub(NEAR).max(1), 1] {
        below = link.run(|client| client.uid_search_in(&UidSet::between(first, last), "UNDELETED"))?.uids;
        below.sort_unstable();
        below.dedup();
        // More than a batch of them says that there is more below it.
        if first == 1 || below.len() > BATCH {
            break;
        }
    }
    let batch = below.split_off(below.len().saturating_sub(BATCH));
    cursor.oldest = match (below.is_empty(), batch.first()) {
        (false, Some(&oldest)) => oldest,
        _ => 1,
    };
    Ok(batch)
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
    if there(link, &unsaid)?.values().any(|&marked| !marked) {
        return Err(ServerError::Refused("The server won’t say what a message it has is.".to_owned()));
    }
    Ok(unlisted.into_iter().map(|(_, reference)| reference).collect())
}

/// Those of `uids` the chosen mailbox has now, each with whether it is marked to be deleted: by what it
/// says of their flags, since a server may answer a search from an index that trails its mailboxes, as
/// iCloud's finds mail deleted a while ago. One that won't say any flags is asked by search after all.
pub(super) fn there<D: Dial>(link: &mut Link<D>, uids: &UidSet) -> Result<HashMap<u32, bool>, ServerError> {
    let fetched = match link.run(|client| client.uid_fetch(uids, "(UID FLAGS)", None)) {
        Err(ServerError::Refused(_)) => {
            let kept = matching(link, uids, "UNDELETED")?.into_iter().map(|uid| (uid, false));
            let marked = matching(link, uids, "DELETED")?.into_iter().map(|uid| (uid, true));
            return Ok(marked.chain(kept).collect());
        }
        fetched => fetched?,
    };
    Ok(fetched.iter().filter_map(|fetch| Some((fetch.uid()?, outline::is_deleted(fetch)))).collect())
}

/// Those of `uids` the chosen mailbox has that `criteria`, Ore's own words, match.
pub(super) fn matching<D: Dial>(
    link: &mut Link<D>,
    uids: &UidSet,
    criteria: &str,
) -> Result<HashSet<u32>, ServerError> {
    Ok(link.run(|client| client.uid_search_in(uids, criteria))?.uids.into_iter().collect())
}

/// The messages `references` names, read again: for each mailbox, a change set with each one the
/// server has as an upsert and each one it hasn't as vanished, or, of a mailbox numbered anew since,
/// one that says so alone. A name this session never wrote names nothing on the server. A mailbox it
/// lists and won't have chosen refuses it all, as a message it has and won't say what it is does: whether
/// it holds them can't be told.
pub(super) fn refetch<D: Dial>(link: &mut Link<D>, references: &[RemoteRef]) -> Result<Vec<ChangeSet>, ServerError> {
    let (by_mailbox, nameless) = by_mailbox(references);
    let mut sets = Vec::new();
    for (mailbox, names) in by_mailbox {
        let mut changes = ChangeSet::new(SyncScope::Mailbox(mailbox.clone()));
        if let Some(selected) = link.open(&mailbox, Choose::Afresh)? {
            let validity = selected.uid_validity;
            changes.reset = names.iter().any(|name| name.validity != validity);
            if !changes.reset {
                changes.upserts = list(link, &mailbox, validity, &Name::uids(&names, validity))?;
                changes.vanished = gone(link, validity, &names, &changes.upserts)?;
            }
        } else {
            changes.vanished = names.iter().map(Name::reference).collect();
        }
        sets.push(changes);
    }
    if !nameless.is_empty() {
        sets.push(ChangeSet { vanished: nameless, ..ChangeSet::new(SyncScope::Account) });
    }
    Ok(sets)
}

/// The whole of the message `reference` names, as its RFC 5322 source. No message is without a
/// byte: a server that gives none of one lost it, or has it deleted from elsewhere (RFC 2180
/// §4.1.3), and what Ore knows of the message is more than that.
pub(super) fn source<D: Dial>(link: &mut Link<D>, reference: &RemoteRef) -> Result<Vec<u8>, ServerError> {
    let gone = || ServerError::Refused("The server no longer has that message.".to_owned());
    let name = Name::of(reference).ok_or_else(gone)?;
    let selected = link.open(&name.mailbox, Choose::AsItWas)?.ok_or_else(gone)?;
    if selected.uid_validity != name.validity {
        return Err(gone());
    }
    let fetched = link.run(|client| client.uid_fetch(&UidSet::of([name.uid]), "(UID BODY.PEEK[])", None))?;
    let source = fetched.into_iter().find_map(|fetch| fetch.into_body("")).ok_or_else(gone)?;
    if source.is_empty() {
        return Err(ServerError::Refused("The server has nothing of that message.".to_owned()));
    }
    Ok(source)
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
    // An answer cut short may have had more to say of a message told of in another.
    let is_cut_short = fetched.iter().any(Fetch::is_cut_short);
    fetched.retain(|fetch| !fetch.is_cut_short());
    if is_cut_short {
        fetched.retain(|fetch| header_block(fetch).is_some());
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
pub(super) fn fetch_each<D: Dial>(link: &mut Link<D>, uids: &UidSet, items: &str) -> Result<Vec<Fetch>, ServerError> {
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
    Some(PreviewPart {
        section: part_id.to_owned(),
        encoding: outline::encoding(single),
        charset: outline::content_type(single).get("charset").map(str::to_owned),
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
