//! Changing what an IMAP server keeps: flags set and cleared, messages moved to another mailbox
//! (which gives them new names there) or deleted for good, drafts filed in Drafts, and the copy of
//! each message sent filed in Sent.

use std::collections::{BTreeMap, HashMap, HashSet};

use ore_core::{Call, Change, DraftSave, Flags, Refile, RemoteMailboxId, RemoteRef, ServerError, Timestamp, Work};
use ore_imap::{Appended, Client, Error, Fetch, Moved, SearchKey, Selected, Store, UidSet};
use ore_mime::builder::Built;
use ore_mime::headers::Headers;
use ore_mime::message::HeaderSummary;

use super::link::{Choose, Dial, Link};
use super::names::{Name, by_mailbox};
use super::outline;
use super::reading::{header_block, there};
use crate::Fate;

/// The flag a message leaves its mailbox by.
const DELETED: &str = "\\Deleted";

/// What the person hears of a mailbox that doesn't keep what they did to its mail, as one another
/// person shares to be read. Its server needn't refuse it: Dovecot answers OK and does nothing.
const READ_ALONE: &str = "You can read the mail in this mailbox, but not change it that way.";

/// Does what `call` asks of each message it names, mailbox by mailbox: what became of each, one it
/// moved with its new name, where the server says. One gone from its mailbox is taken for done, as the
/// server doesn't tell: the next sync says what became of it. One in a mailbox that is gone went with
/// it. One named under a UIDVALIDITY that no longer holds has another name, and can be asked nothing by
/// this one: a deletion of it is over (RFC 4549 §4.1), for it to show again, and a change waits for its
/// name. One in a mailbox the server has and won't have chosen, or that doesn't keep what is asked, refuses
/// the call. `retried`: the call may have been done in part already.
pub(super) fn perform<D: Dial>(
    link: &mut Link<D>,
    call: &Call,
    retried: bool,
) -> Result<Vec<(RemoteRef, Fate)>, ServerError> {
    let target = match &call.work {
        Work::Change(change) => target(change)?,
        Work::DeleteForever | Work::LetGo(_) => None,
    };
    let mut copies = Copies::of(retried);
    let (by_mailbox, nameless) = by_mailbox(&call.references);
    let mut fates: Vec<(RemoteRef, Fate)> = nameless.into_iter().map(|name| (name, Fate::Gone)).collect();
    for (mailbox, names) in by_mailbox {
        let Some(selected) = link.open(&mailbox, Choose::AsItWas)? else {
            fates.extend(names.iter().map(|name| (name.reference(), Fate::Gone)));
            continue;
        };
        let validity = selected.uid_validity;
        let (names, stale): (Vec<Name>, Vec<Name>) = names.into_iter().partition(|name| name.validity == validity);
        let stale_fate = if call.work.deletes() { Fate::Gone } else { Fate::Elsewhere };
        fates.extend(stale.iter().map(|name| (name.reference(), stale_fate.clone())));
        let set = UidSet::of(Name::uids(&names, validity));
        if set.is_empty() {
            continue;
        }
        let moved = on_those_there(link, &mailbox, validity, set, |link, set| {
            let work = perform_in(link, &call.work, &mailbox, &selected, set, target, &mut copies);
            // Refused past its copying, it left copies where they go.
            copies.retried |= work.is_err();
            work
        })?;
        let mut renamed: HashMap<RemoteRef, RemoteRef> = moved.into_iter().collect();
        let done = |name: &Name| {
            let reference = name.reference();
            let renamed = renamed.remove(&reference);
            (reference, Fate::Done { renamed })
        };
        fates.extend(names.iter().map(done));
    }
    Ok(fates)
}

/// Does `work` on the messages of `set` in `mailbox`, chosen as `selected`, moving them to
/// `target` if that is elsewhere: the messages it moved, each with its new name, where the server says. The
/// mailbox keeps all of it, or none of it is done.
fn perform_in<D: Dial>(
    link: &mut Link<D>,
    work: &Work,
    mailbox: &RemoteMailboxId,
    selected: &Selected,
    set: UidSet,
    target: Option<&RemoteMailboxId>,
    copies: &mut Copies,
) -> Result<Vec<(RemoteRef, RemoteRef)>, ServerError> {
    let target = target.filter(|target| *target != mailbox);
    let Work::Change(change) = work else {
        allowed(selected, Flags::empty(), true)?;
        return link.run(|client| client.uid_expunge(&set)).map(|()| Vec::new());
    };
    let (added, removed) = (outline::kept(change.set, selected), outline::kept(change.clear, selected));
    allowed(selected, added.union(removed), target.is_some())?;
    store(link, &set, Store::Add, added)?;
    store(link, &set, Store::Remove, removed)?;
    match target {
        Some(target) => move_to(link, mailbox, selected.uid_validity, set, target, copies),
        None => Ok(Vec::new()),
    }
}

/// Refuses a change to `flags`, or one by which mail `leaves` the mailbox chosen as `selected`,
/// where that says it doesn't keep it.
fn allowed(selected: &Selected, flags: Flags, leaves: bool) -> Result<(), ServerError> {
    let mut asked = outline::flag_names(flags).into_iter().chain(leaves.then_some(DELETED));
    if asked.all(|flag| selected.keeps(flag)) { Ok(()) } else { Err(ServerError::Refused(READ_ALONE.to_owned())) }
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
    let there = still_there(link, mailbox, validity, &set)?;
    if set.uids().all(|uid| there.contains_key(&uid)) {
        return Err(refusal);
    }
    if there.is_empty() { Ok(T::default()) } else { work(link, UidSet::of(there.into_keys())) }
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
/// its new name, where the server says (UIDPLUS). On a server without MOVE, a try before may have left
/// `copies` where they went.
pub(super) fn move_to<D: Dial>(
    link: &mut Link<D>,
    from: &RemoteMailboxId,
    validity: u32,
    set: UidSet,
    to: &RemoteMailboxId,
    copies: &mut Copies,
) -> Result<Vec<(RemoteRef, RemoteRef)>, ServerError> {
    let went = if link.offers("MOVE")? {
        named(to, file_in(link, from, to, |client, to| client.uid_move(&set, to))?)
    } else {
        copy_over(link, from, validity, &set, to, copies)?
    };
    let renamed = |(uid, name): (u32, Name)| (Name::new(from, validity, uid).reference(), name.reference());
    Ok(went.into_iter().map(renamed).collect())
}

/// Moves the messages of `set` as [`move_to`] does on a server without MOVE: each is copied, those a try
/// before left copies of aside, then deleted. Each ends in one mailbox alone, as a server that moves
/// leaves it (RFC 6851 §3.3): where the server won't copy them all, or delete them, their copies are taken
/// back, and the move is refused.
fn copy_over<D: Dial>(
    link: &mut Link<D>,
    from: &RemoteMailboxId,
    validity: u32,
    set: &UidSet,
    to: &RemoteMailboxId,
    copies: &mut Copies,
) -> Result<BTreeMap<u32, Name>, ServerError> {
    let before = if copies.retried { copied(link, from, set, to, &copies.taken)? } else { BTreeMap::new() };
    let rest = UidSet::of(set.uids().filter(|uid| !before.contains_key(uid)));
    let mut made = Vec::new();
    let done = file_in(link, from, to, |client, to| client.uid_copy(&rest, to, &mut made));
    let mut made = named(to, made);
    if let Err(ServerError::Refused(_)) = done {
        take_back(link, to, made.into_values())?;
        return done.map(|()| BTreeMap::new());
    }
    done?;
    made.extend(before);
    copies.taken.extend(made.values().map(|copy| copy.uid));

    let Err((why, kept)) = delete(link, from, validity, set)? else { return Ok(made) };
    let unsaid = UidSet::of(kept.uids().filter(|uid| !made.contains_key(uid)));
    let theirs = copied(link, from, &unsaid, to, &copies.taken)?;
    let made = made.into_iter().filter_map(|(uid, copy)| kept.contains(uid).then_some(copy));
    take_back(link, to, made.chain(theirs.into_values()))?;
    Err(ServerError::Refused(why))
}

/// Deletes `copies` from `mailbox`, whose originals stay where they are. A server that won't keeps both, and
/// both are shown.
fn take_back<D: Dial>(
    link: &mut Link<D>,
    mailbox: &RemoteMailboxId,
    copies: impl Iterator<Item = Name>,
) -> Result<(), ServerError> {
    let copies: Vec<Name> = copies.collect();
    if copies.is_empty() {
        return Ok(());
    }
    let Some(chosen) = link.open(mailbox, Choose::AsItWas)? else { return Ok(()) };
    match link.run(|client| client.uid_expunge(&UidSet::of(Name::uids(&copies, chosen.uid_validity)))) {
        Ok(()) | Err(ServerError::Refused(_)) => Ok(()),
        Err(error) => Err(error),
    }
}

/// Does `file`, which files messages of `from` in `to`.
fn file_in<D: Dial, T>(
    link: &mut Link<D>,
    from: &RemoteMailboxId,
    to: &RemoteMailboxId,
    mut file: impl FnMut(&mut Client<D::Connection>, &[u8]) -> Result<T, Error>,
) -> Result<T, ServerError> {
    link.filing_in(to, |link| {
        link.select(from, Choose::AsItWas)?;
        link.run(|client| file(client, to.as_str().as_bytes()))
    })
}

/// Where each message that `went` to `mailbox` is, by the UID it had.
fn named(mailbox: &RemoteMailboxId, went: Vec<Moved>) -> BTreeMap<u32, Name> {
    let named = |Moved { validity, uids }: Moved| {
        uids.into_iter().map(move |(old, new)| (old, Name::new(mailbox, validity, new)))
    };
    went.into_iter().flat_map(named).collect()
}

/// Deletes the messages of `set` from `mailbox`, chosen under `validity`, or gives why the server
/// won't, with those it keeps. One marked deleted is gone, whoever expunges it; and a server may refuse them all
/// for one someone else took away.
fn delete<D: Dial>(
    link: &mut Link<D>,
    mailbox: &RemoteMailboxId,
    validity: u32,
    set: &UidSet,
) -> Result<Result<(), (String, UidSet)>, ServerError> {
    let mut set = set.clone();
    loop {
        link.select(mailbox, Choose::AsItWas)?;
        let why = match link.run(|client| client.uid_expunge(&set)) {
            Err(ServerError::Refused(why)) => why,
            done => return done.map(Ok),
        };
        let there = still_there(link, mailbox, validity, &set)?;
        let kept = UidSet::of(there.into_iter().filter(|(_, marked)| !marked).map(|(uid, _)| uid));
        if kept.is_empty() {
            return Ok(Ok(()));
        }
        if set.uids().all(|uid| kept.contains(uid)) {
            return Ok(Err((why, set)));
        }
        set = kept;
    }
}

/// Those of the messages of `set` in `mailbox`, chosen under `validity` before, that it has now, each with
/// whether it is marked to be deleted.
fn still_there<D: Dial>(
    link: &mut Link<D>,
    mailbox: &RemoteMailboxId,
    validity: u32,
    set: &UidSet,
) -> Result<HashMap<u32, bool>, ServerError> {
    match link.open(mailbox, Choose::Afresh)? {
        Some(selected) if selected.uid_validity == validity => there(link, set),
        _ => Ok(HashMap::new()),
    }
}

/// The messages of `set` in `from` that have a copy in `to`, of the same Message-ID and size: each by
/// its UID with its copy's name, a copy of its own that isn't among those `taken` already. The size
/// tells a copy from another message of that id, as a note to oneself has one in Sent and one that
/// came. One without a Message-ID can't be told apart, and isn't among them.
fn copied<D: Dial>(
    link: &mut Link<D>,
    from: &RemoteMailboxId,
    set: &UidSet,
    to: &RemoteMailboxId,
    taken: &HashSet<u32>,
) -> Result<BTreeMap<u32, Name>, ServerError> {
    let mut copied: BTreeMap<u32, Name> = BTreeMap::new();
    link.select(from, Choose::AsItWas)?;
    let originals = identified(link, set)?;
    if originals.is_empty() {
        return Ok(copied);
    }
    let Some(target) = link.open(to, Choose::AsItWas)? else { return Ok(copied) };
    for original in originals {
        let same = with_message_id(link, &original.message_id)?;
        let is_taken = |uid| taken.contains(&uid) || copied.values().any(|copy| copy.uid == uid);
        let is_copy = |found: &&Identified| found.size == original.size && !is_taken(found.uid);
        if let Some(copy) = same.iter().rev().find(is_copy) {
            copied.insert(original.uid, Name::new(to, target.uid_validity, copy.uid));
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

/// Files `message`, the draft `save` uploads, in the server's Drafts, flagged as a draft: the name it
/// is kept under. It isn't filed again where a try before this one, on this connection (`again`) or
/// an earlier one, filed it and never heard so.
pub(super) fn save_draft<D: Dial>(
    link: &mut Link<D>,
    save: &DraftSave,
    message: &Built,
    again: bool,
) -> Result<RemoteRef, ServerError> {
    let filed_before = if again || save.tries > 1 { filed(link, &save.mailbox, &message.message_id)? } else { None };
    let kept = match filed_before {
        Some(kept) => kept,
        None => file_draft(link, save, message)?,
    };
    Ok(kept.reference())
}

/// Files `copy`, the copy its sender keeps of a message that went, in `mailbox`, read and dated
/// when it went: unless a message with its Message-ID is there already, which a try before this
/// one, or a server that keeps what it sends, filed. A server's own that came while Ore's was on its
/// way there is the one kept.
pub(super) fn file_sent<D: Dial>(
    link: &mut Link<D>,
    mailbox: &RemoteMailboxId,
    copy: &Built,
) -> Result<(), ServerError> {
    if link.open(mailbox, Choose::Afresh)?.is_some() && !with_message_id(link, &copy.message_id)?.is_empty() {
        return Ok(());
    }
    let filed = append(link, mailbox, Flags::SEEN, HeaderSummary::of_message(&copy.header()).date, copy)?;
    filed.map_or(Ok(()), |filed| give_way(link, mailbox, &copy.message_id, filed))
}

/// Deletes the copy Ore `filed` in `mailbox` of the message `message_id` names, where there is another.
fn give_way<D: Dial>(
    link: &mut Link<D>,
    mailbox: &RemoteMailboxId,
    message_id: &str,
    filed: Appended,
) -> Result<(), ServerError> {
    let is_as_named = |selected: Selected| selected.uid_validity == filed.validity;
    if !link.open(mailbox, Choose::Afresh)?.is_some_and(is_as_named) {
        return Ok(());
    }
    let copies = with_message_id(link, message_id)?;
    if copies.len() < 2 || copies.iter().all(|copy| copy.uid != filed.uid) {
        return Ok(());
    }
    link.run(|client| client.uid_expunge(&UidSet::of([filed.uid])))
}

/// Files `message`, the draft `save` uploads, in the server's Drafts: the name it is kept under.
fn file_draft<D: Dial>(link: &mut Link<D>, save: &DraftSave, message: &Built) -> Result<Name, ServerError> {
    match append(link, &save.mailbox, save.flags.union(Flags::DRAFT), Some(save.stamp.date), message)? {
        Some(appended) => Ok(Name::new(&save.mailbox, appended.validity, appended.uid)),
        None => filed(link, &save.mailbox, &message.message_id)?
            .ok_or_else(|| ServerError::Garbled("The server kept the draft where Ore can’t find it.".to_owned())),
    }
}

/// Files `message` in `mailbox`, flagged `flags` and dated `date`: where it went, when the server says.
fn append<D: Dial>(
    link: &mut Link<D>,
    mailbox: &RemoteMailboxId,
    flags: Flags,
    date: Option<Timestamp>,
    message: &Built,
) -> Result<Option<Appended>, ServerError> {
    let flags = outline::flag_names(flags);
    let source = message.bytes();
    link.filing_in(mailbox, |link| link.run(|client| client.append(mailbox.as_str().as_bytes(), &flags, date, &source)))
}

/// Where in `mailbox` the server keeps the message with Message-ID `message_id`, the newest of them,
/// which each save of a draft has its own of. None when it isn't there.
pub(super) fn filed<D: Dial>(
    link: &mut Link<D>,
    mailbox: &RemoteMailboxId,
    message_id: &str,
) -> Result<Option<Name>, ServerError> {
    let Some(selected) = link.open(mailbox, Choose::Afresh)? else { return Ok(None) };
    let newest = with_message_id(link, message_id)?.pop();
    Ok(newest.map(|newest| Name::new(mailbox, selected.uid_validity, newest.uid)))
}

#[cfg(test)]
mod tests;
