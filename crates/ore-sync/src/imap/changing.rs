//! Changing what an IMAP server keeps: flags set and cleared, messages moved to another mailbox
//! (which gives them new names there) or deleted for good, drafts filed in place of the copy they
//! replace, and the copy of each message sent filed in Sent.

use std::collections::{BTreeMap, HashSet};

use ore_core::{Call, Change, DraftSave, Flags, Refile, RemoteMailboxId, RemoteRef, ServerError, Work};
use ore_imap::{Fetch, SearchKey, Store, UidSet};
use ore_mime::headers::Headers;
use ore_mime::message::HeaderSummary;

use super::link::{Choose, Dial, Link};
use super::names::Name;
use super::outline;
use super::reading::header_block;

/// Does what `call` asks of each message it names, mailbox by mailbox: the messages it moved,
/// each with its new name, where the server says. A message named under a UIDVALIDITY that no
/// longer holds, or in a mailbox that is gone, is passed over: the next sync says what became of
/// it. `retried`: the call may have been done in part already.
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
    let mut renamed = Vec::new();
    for (mailbox, names) in by_mailbox {
        let selected = match link.select(&mailbox, Choose::AsItWas) {
            Err(ServerError::Refused(_)) => continue,
            selected => selected?,
        };
        let validity = selected.uid_validity;
        let set = UidSet::of(names.iter().filter(|name| name.validity == validity).map(|name| name.uid));
        if set.is_empty() {
            continue;
        }
        match &call.work {
            Work::DeleteForever => link.run(|client| client.uid_expunge(&set))?,
            Work::Change(change) => {
                store(link, &set, Store::Add, change.set)?;
                store(link, &set, Store::Remove, change.clear)?;
                if let Some(target) = target.filter(|target| **target != mailbox) {
                    renamed.extend(move_to(link, &mailbox, validity, set, target, retried)?);
                }
            }
        }
    }
    Ok(renamed)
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

/// Moves the messages of `set` from `from`, chosen under `validity`, to `to`: each one moved with
/// its new name, where the server says (UIDPLUS). Without MOVE a message is copied, then
/// deleted: a try cut short between the two left a copy where it went, which isn't copied again.
pub(super) fn move_to<D: Dial>(
    link: &mut Link<D>,
    from: &RemoteMailboxId,
    validity: u32,
    mut set: UidSet,
    to: &RemoteMailboxId,
    retried: bool,
) -> Result<Vec<(RemoteRef, RemoteRef)>, ServerError> {
    let mut renamed = Vec::new();
    if retried && !link.offers("MOVE")? {
        let copied = copied_before(link, from, &set, to)?;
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
    link.select(from, Choose::AsItWas)?;
    if let Some(moved) = link.run(|client| client.uid_move(&set, to.as_str().as_bytes()))? {
        renamed.extend(moved.uids.iter().map(|&(old, new)| {
            (Name::new(from, validity, old).reference(), Name::new(to, moved.validity, new).reference())
        }));
    }
    Ok(renamed)
}

/// The messages of `set` in `from` that have a copy in `to` already, found by their Message-ID:
/// each with its copy's name, no copy taken for two. One without a Message-ID can't be told
/// apart, and isn't among them.
fn copied_before<D: Dial>(
    link: &mut Link<D>,
    from: &RemoteMailboxId,
    set: &UidSet,
    to: &RemoteMailboxId,
) -> Result<Vec<(u32, Name)>, ServerError> {
    link.select(from, Choose::AsItWas)?;
    let originals = message_ids(link, set)?;
    if originals.is_empty() {
        return Ok(Vec::new());
    }
    let target = link.select(to, Choose::AsItWas)?;
    let mut taken = HashSet::new();
    let mut copied = Vec::new();
    for (uid, message_id) in originals {
        let copies = with_message_id(link, &message_id)?;
        if let Some(&copy) = copies.iter().rev().find(|copy| !taken.contains(*copy)) {
            taken.insert(copy);
            copied.push((uid, Name::new(to, target.uid_validity, copy)));
        }
    }
    Ok(copied)
}

/// The Message-ID of each message of `set` in the mailbox chosen that has one, by UID.
pub(super) fn message_ids<D: Dial>(link: &mut Link<D>, set: &UidSet) -> Result<Vec<(u32, String)>, ServerError> {
    let fetched = link.run(|client| client.uid_fetch(set, "(UID BODY.PEEK[HEADER.FIELDS (MESSAGE-ID)])", None))?;
    let message_id = |fetch: &Fetch| HeaderSummary::new(&Headers::parse(header_block(fetch)?)).message_id;
    Ok(fetched.iter().filter_map(|fetch| Some((fetch.uid()?, message_id(fetch)?))).collect())
}

/// The messages in the mailbox chosen whose Message-ID is `message_id`, by UID, ascending. A
/// server finds a header field by any text in it, so each one it finds is checked for the id
/// whole: one whose id only holds this one is another message.
fn with_message_id<D: Dial>(link: &mut Link<D>, message_id: &str) -> Result<Vec<u32>, ServerError> {
    let found = link.run(|client| client.uid_search_keys(&[SearchKey::Header("Message-ID", message_id.to_owned())]))?;
    if found.uids.is_empty() {
        return Ok(Vec::new());
    }
    let mut same: Vec<u32> = message_ids(link, &UidSet::of(found.uids))?
        .into_iter()
        .filter(|(_, id)| id == message_id)
        .map(|(uid, _)| uid)
        .collect();
    same.sort_unstable();
    Ok(same)
}

/// Files `source`, the draft `save` uploads, in the server's Drafts, flagged as a draft, then
/// deletes the copy it replaces: the name it is kept under.
pub(super) fn save_draft<D: Dial>(
    link: &mut Link<D>,
    save: &DraftSave,
    source: &[u8],
) -> Result<RemoteRef, ServerError> {
    let flags = outline::flag_names(save.flags.union(Flags::DRAFT));
    let mailbox = save.mailbox.as_str().as_bytes();
    let appended = link.run(|client| client.append(mailbox, &flags, Some(save.stamp.date), source))?;
    let kept = match appended {
        Some(appended) => Name::new(&save.mailbox, appended.validity, appended.uid),
        None => filed_just_now(link, &save.mailbox, source)?,
    };
    if let Some(replaced) = &save.replacing {
        delete(link, replaced)?;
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
    link.select(mailbox, Choose::Afresh)?;
    if !with_message_id(link, message_id)?.is_empty() {
        return Ok(());
    }
    let flags = outline::flag_names(Flags::SEEN);
    let date = HeaderSummary::of_message(copy).date;
    link.run(|client| client.append(mailbox.as_str().as_bytes(), &flags, date, copy)).map(drop)
}

/// Where a server that didn't say keeps `source`, filed in `mailbox` just now: the newest message
/// there with its Message-ID, which each save of a draft has its own of.
fn filed_just_now<D: Dial>(link: &mut Link<D>, mailbox: &RemoteMailboxId, source: &[u8]) -> Result<Name, ServerError> {
    let lost = || ServerError::Garbled("The server kept the draft where Ore can’t find it.".to_owned());
    let message_id = HeaderSummary::of_message(source).message_id.ok_or_else(lost)?;
    let selected = link.select(mailbox, Choose::Afresh)?;
    let newest = with_message_id(link, &message_id)?.pop().ok_or_else(lost)?;
    Ok(Name::new(mailbox, selected.uid_validity, newest))
}

/// Deletes the message `reference` names for good, passing over one the server no longer has.
fn delete<D: Dial>(link: &mut Link<D>, reference: &RemoteRef) -> Result<(), ServerError> {
    let Some(name) = Name::of(reference) else { return Ok(()) };
    let selected = match link.select(&name.mailbox, Choose::AsItWas) {
        Err(ServerError::Refused(_)) => return Ok(()),
        selected => selected?,
    };
    if selected.uid_validity == name.validity {
        link.run(|client| client.uid_expunge(&UidSet::of([name.uid])))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
