//! Changing what an IMAP server keeps: flags set and cleared, messages moved to another mailbox
//! (which gives them new names there) or deleted for good, drafts filed in place of the copy they
//! replace, and the copy of each message sent filed in Sent.

use std::collections::{BTreeMap, HashSet};

use ore_core::{Call, Change, DraftSave, Flags, Refile, RemoteMailboxId, RemoteRef, ServerError, Timestamp, Work};
use ore_imap::{Appended, Fetch, SearchKey, Selected, Store, UidSet};
use ore_mime::headers::Headers;
use ore_mime::message::HeaderSummary;

use super::link::{Choose, Dial, Link};
use super::names::Name;
use super::outline;
use super::reading::{header_block, matching};

/// Does what `call` asks of each message it names, mailbox by mailbox: the messages it moved,
/// each with its new name, where the server says. A message named under a UIDVALIDITY that no
/// longer holds, or in a mailbox that is gone, or gone itself, is passed over: the next sync says
/// what became of it. One in a mailbox the server has and won't have chosen refuses the call.
/// `retried`: the call may have been done in part already.
pub(super) fn perform<D: Dial>(
    link: &mut Link<D>,
    call: &Call,
    retried: bool,
) -> Result<Vec<(RemoteRef, RemoteRef)>, ServerError> {
    let target = match &call.work {
        Work::Change(change) => target(change)?,
        Work::DeleteForever => None,
    };
    let mut by_mailbox: BTreeMap<RemoteMailboxId, Vec<Name>> = BTreeMap::new();
    for name in call.references.iter().filter_map(Name::of) {
        by_mailbox.entry(name.mailbox.clone()).or_default().push(name);
    }
    let mut copies = Copies::of(retried);
    let mut renamed = Vec::new();
    for (mailbox, names) in by_mailbox {
        let Some(selected) = link.open(&mailbox, Choose::AsItWas)? else { continue };
        let validity = selected.uid_validity;
        let set = UidSet::of(names.iter().filter(|name| name.validity == validity).map(|name| name.uid));
        if set.is_empty() {
            continue;
        }
        let moved = on_those_there(link, &mailbox, validity, set, |link, set| {
            let work = perform_in(link, &call.work, &mailbox, &selected, set, target, &mut copies);
            // Refused past its copying, it left copies where they go.
            copies.retried |= work.is_err();
            work
        })?;
        renamed.extend(moved);
    }
    Ok(renamed)
}

/// Does `work` on the messages of `set` in `mailbox`, chosen as `selected`, moving them to
/// `target` if that is elsewhere: the messages it moved, as [`perform`] gives them.
fn perform_in<D: Dial>(
    link: &mut Link<D>,
    work: &Work,
    mailbox: &RemoteMailboxId,
    selected: &Selected,
    set: UidSet,
    target: Option<&RemoteMailboxId>,
    copies: &mut Copies,
) -> Result<Vec<(RemoteRef, RemoteRef)>, ServerError> {
    let Work::Change(change) = work else {
        return link.run(|client| client.uid_expunge(&set)).map(|()| Vec::new());
    };
    store(link, &set, Store::Add, outline::kept(change.set, selected))?;
    store(link, &set, Store::Remove, outline::kept(change.clear, selected))?;
    match target.filter(|target| *target != mailbox) {
        Some(target) => move_to(link, mailbox, selected.uid_validity, set, target, copies),
        None => Ok(Vec::new()),
    }
}

/// Does `work` on the messages of `set` in `mailbox`, chosen under `validity`. A server refuses
/// what names a message someone else took away since the mailbox was chosen (RFC 2180), and so all
/// that was asked with it: refused, `work` is done on those there still, when they are fewer.
fn on_those_there<D: Dial, T: Default>(
    link: &mut Link<D>,
    mailbox: &RemoteMailboxId,
    validity: u32,
    set: UidSet,
    mut work: impl FnMut(&mut Link<D>, UidSet) -> Result<T, ServerError>,
) -> Result<T, ServerError> {
    let refusal = match work(link, set.clone()) {
        Err(ServerError::Refused(why)) => ServerError::Refused(why),
        done => return done,
    };
    let there = match link.open(mailbox, Choose::Afresh)? {
        Some(selected) if selected.uid_validity == validity => matching(link, &set, "ALL")?,
        _ => HashSet::new(),
    };
    if set.uids().all(|uid| there.contains(&uid)) {
        return Err(refusal);
    }
    if there.is_empty() { Ok(T::default()) } else { work(link, UidSet::of(there)) }
}

/// Where `change` files its messages: the one mailbox a message on an IMAP server is in.
fn target(change: &Change<RemoteMailboxId>) -> Result<Option<&RemoteMailboxId>, ServerError> {
    match &change.refile {
        None => Ok(None),
        Some(Refile::To(mailboxes)) if mailboxes.len() == 1 => Ok(mailboxes.first()),
        Some(_) => Err(ServerError::Refused("A message on this server is in one mailbox at a time.".to_owned())),
    }
}

/// Sets `flags` on the messages of `set`, or clears them.
pub(super) fn store<D: Dial>(link: &mut Link<D>, set: &UidSet, store: Store, flags: Flags) -> Result<(), ServerError> {
    let names = outline::flag_names(flags);
    if names.is_empty() {
        return Ok(());
    }
    link.run(|client| client.uid_store(set, store, &names))
}

/// The copies a try of a call before this one may have left where the call moves its messages, on
/// a server without MOVE. Each stands for one original alone, whichever mailbox that was in.
pub(super) struct Copies {
    retried: bool,
    /// The UIDs of those an original was found for.
    taken: HashSet<u32>,
}

impl Copies {
    /// Those of a call: none on its first try, unless it is `retried`.
    pub fn of(retried: bool) -> Self {
        Self { retried, taken: HashSet::new() }
    }
}

/// Moves the messages of `set` from `from`, chosen under `validity`, to `to`: each one moved with
/// its new name, where the server says (UIDPLUS). Without MOVE a message is copied, then
/// deleted: a try cut short between the two left a copy where it went, among `copies`, which isn't
/// copied again.
pub(super) fn move_to<D: Dial>(
    link: &mut Link<D>,
    from: &RemoteMailboxId,
    validity: u32,
    mut set: UidSet,
    to: &RemoteMailboxId,
    copies: &mut Copies,
) -> Result<Vec<(RemoteRef, RemoteRef)>, ServerError> {
    let mut renamed = Vec::new();
    if copies.retried && !link.offers("MOVE")? {
        let copied = copied_before(link, from, &set, to, &mut copies.taken)?;
        if !copied.is_empty() {
            let done = UidSet::of(copied.iter().map(|(uid, _)| *uid));
            link.select(from, Choose::AsItWas)?;
            link.run(|client| client.uid_expunge(&done))?;
            let named =
                copied.into_iter().map(|(uid, copy)| (Name::new(from, validity, uid).reference(), copy.reference()));
            renamed.extend(named);
            set = UidSet::of(set.uids().filter(|&uid| !done.contains(uid)));
        }
    }
    let moves = link.filing_in(to, |link| {
        link.select(from, Choose::AsItWas)?;
        link.run(|client| client.uid_move(&set, to.as_str().as_bytes()))
    })?;
    for moved in moves {
        renamed.extend(moved.uids.iter().map(|&(old, new)| {
            (Name::new(from, validity, old).reference(), Name::new(to, moved.validity, new).reference())
        }));
    }
    Ok(renamed)
}

/// The messages of `set` in `from` that have a copy in `to` already, of the same Message-ID and
/// size: each with its copy's name, added to `taken`, which none is found among. The size tells a
/// copy from another message of that id, as a note to oneself has one in Sent and one that came. One
/// without a Message-ID can't be told apart, and isn't among them.
fn copied_before<D: Dial>(
    link: &mut Link<D>,
    from: &RemoteMailboxId,
    set: &UidSet,
    to: &RemoteMailboxId,
    taken: &mut HashSet<u32>,
) -> Result<Vec<(u32, Name)>, ServerError> {
    link.select(from, Choose::AsItWas)?;
    let originals = identified(link, set)?;
    if originals.is_empty() {
        return Ok(Vec::new());
    }
    let Some(target) = link.open(to, Choose::AsItWas)? else { return Ok(Vec::new()) };
    let mut copied = Vec::new();
    for original in originals {
        let same = with_message_id(link, &original.message_id)?;
        let is_copy = |found: &&Identified| found.size == original.size && !taken.contains(&found.uid);
        if let Some(copy) = same.iter().rev().find(is_copy) {
            taken.insert(copy.uid);
            copied.push((original.uid, Name::new(to, target.uid_validity, copy.uid)));
        }
    }
    Ok(copied)
}

/// A message in the mailbox chosen, by what tells it from others there.
pub(super) struct Identified {
    pub uid: u32,
    pub message_id: String,
    /// How many bytes it takes whole, which a copy of it takes too.
    size: Option<u64>,
}

/// Each message of `set` in the mailbox chosen that has a Message-ID.
pub(super) fn identified<D: Dial>(link: &mut Link<D>, set: &UidSet) -> Result<Vec<Identified>, ServerError> {
    let items = "(UID RFC822.SIZE BODY.PEEK[HEADER.FIELDS (MESSAGE-ID)])";
    let fetched = link.run(|client| client.uid_fetch(set, items, None))?;
    let identified = |fetch: &Fetch| {
        let message_id = HeaderSummary::new(&Headers::parse(header_block(fetch)?)).message_id?;
        Some(Identified { uid: fetch.uid()?, message_id, size: fetch.size() })
    };
    Ok(fetched.iter().filter_map(identified).collect())
}

/// The messages in the mailbox chosen whose Message-ID is `message_id`, by UID, ascending. A
/// server finds a header field by any text in it, so each one it finds is checked for the id
/// whole: one whose id only holds this one is another message. One marked to be deleted is as good
/// as gone.
fn with_message_id<D: Dial>(link: &mut Link<D>, message_id: &str) -> Result<Vec<Identified>, ServerError> {
    let keys = [SearchKey::Header("Message-ID", message_id.to_owned()), SearchKey::Undeleted];
    let found = link.run(|client| client.uid_search_keys(&keys))?;
    if found.uids.is_empty() {
        return Ok(Vec::new());
    }
    let mut same = identified(link, &UidSet::of(found.uids))?;
    same.retain(|found| found.message_id == message_id);
    same.sort_unstable_by_key(|found| found.uid);
    Ok(same)
}

/// Files `source`, the draft `save` uploads, in the server's Drafts, flagged as a draft, then
/// deletes the copy it replaces, passing over one the server no longer has: the name it is kept
/// under. Where that copy can't be reached it isn't filed at all, rather than kept twice; nor is it
/// where a try before this one, on this connection (`again`) or an earlier one, filed it and never
/// heard so. Once it is filed it is kept, whatever becomes of the copy it replaces: one the server
/// won't delete stays there, a draft of its own.
pub(super) fn save_draft<D: Dial>(
    link: &mut Link<D>,
    save: &DraftSave,
    source: &[u8],
    again: bool,
) -> Result<RemoteRef, ServerError> {
    let mut replaced = save.replacing.as_ref().and_then(Name::of);
    if let Some(name) = &replaced {
        let there = link.open(&name.mailbox, Choose::AsItWas)?;
        replaced = replaced.filter(|name| there.is_some_and(|there| there.uid_validity == name.validity));
    }
    let filed_before = if again || save.tries > 1 { filed(link, &save.mailbox, source)? } else { None };
    let kept = match filed_before {
        Some(kept) => kept,
        None => file_draft(link, save, source)?,
    };
    // Sync may have found the copy a try before left, and named it as the one to replace.
    if let Some(replaced) = replaced.filter(|replaced| *replaced != kept) {
        let Name { mailbox, validity, uid } = &replaced;
        let deleted = link.select(mailbox, Choose::AsItWas).and_then(|_| {
            on_those_there(link, mailbox, *validity, UidSet::of([*uid]), |link, set| {
                link.run(|client| client.uid_expunge(&set))
            })
        });
        match deleted {
            Ok(()) | Err(ServerError::Refused(_)) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(kept.reference())
}

/// Files `copy`, the copy its sender keeps of a message that went as `message_id`, in `mailbox`,
/// read and dated when it went: unless a message with that Message-ID is there already, which a
/// try before this one, or a server that keeps what it sends, filed.
pub(super) fn file_sent<D: Dial>(
    link: &mut Link<D>,
    mailbox: &RemoteMailboxId,
    copy: &[u8],
    message_id: &str,
) -> Result<(), ServerError> {
    if link.open(mailbox, Choose::Afresh)?.is_some() && !with_message_id(link, message_id)?.is_empty() {
        return Ok(());
    }
    append(link, mailbox, Flags::SEEN, HeaderSummary::of_message(copy).date, copy).map(drop)
}

/// Files `source`, the draft `save` uploads, in the server's Drafts: the name it is kept under.
fn file_draft<D: Dial>(link: &mut Link<D>, save: &DraftSave, source: &[u8]) -> Result<Name, ServerError> {
    match append(link, &save.mailbox, save.flags.union(Flags::DRAFT), Some(save.stamp.date), source)? {
        Some(appended) => Ok(Name::new(&save.mailbox, appended.validity, appended.uid)),
        None => filed(link, &save.mailbox, source)?
            .ok_or_else(|| ServerError::Garbled("The server kept the draft where Ore can’t find it.".to_owned())),
    }
}

/// Files `source` in `mailbox`, flagged `flags` and dated `date`: where it went, when the server says.
fn append<D: Dial>(
    link: &mut Link<D>,
    mailbox: &RemoteMailboxId,
    flags: Flags,
    date: Option<Timestamp>,
    source: &[u8],
) -> Result<Option<Appended>, ServerError> {
    let flags = outline::flag_names(flags);
    link.filing_in(mailbox, |link| link.run(|client| client.append(mailbox.as_str().as_bytes(), &flags, date, source)))
}

/// Where in `mailbox` the server keeps `source`: the newest message there with its Message-ID,
/// which each save of a draft has its own of. None when it isn't there.
pub(super) fn filed<D: Dial>(
    link: &mut Link<D>,
    mailbox: &RemoteMailboxId,
    source: &[u8],
) -> Result<Option<Name>, ServerError> {
    let Some(message_id) = HeaderSummary::of_message(source).message_id else { return Ok(None) };
    let Some(selected) = link.open(mailbox, Choose::Afresh)? else { return Ok(None) };
    let newest = with_message_id(link, &message_id)?.pop();
    Ok(newest.map(|newest| Name::new(mailbox, selected.uid_validity, newest.uid)))
}

#[cfg(test)]
mod tests;
