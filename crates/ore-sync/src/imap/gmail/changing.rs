//! Changing what Gmail keeps over IMAP: flags set and cleared, labels put on and taken off, mail
//! moved into Trash and Spam and out of them, deleted for good, and drafts.
//!
//! A message in All Mail is filed by its labels (X-GM-LABELS); moved into Trash or Spam, it
//! leaves All Mail for that folder, and takes the name it has there. One taken out of Trash or
//! Spam is moved to the Inbox, the one way back Gmail gives, and comes back into All Mail under a
//! new UID, found by Gmail's id for it (X-GM-MSGID) among those All Mail gave since; the labels the
//! change puts on follow, and the Inbox comes off again when the change didn't put it there.
//! Deleting for good is Gmail's own way: the message moved to Trash, then expunged there.
//!
//! A draft is filed in Gmail's Drafts, which files it in All Mail too, where it is named: the
//! newest message All Mail gave since that carries its Message-ID. The copy it replaces is
//! deleted for good.

use std::collections::BTreeMap;

use ore_core::{Call, DraftSave, Flags, Refile, RemoteMailboxId, RemoteRef, ServerError, Work};
use ore_imap::{Store, UidSet};

use super::super::changing::{message_ids, move_to, store};
use super::super::link::{Choose, Dial, Link};
use super::super::names::Name;
use super::super::outline;
use super::places::{Folder, Places, Said};

/// What a change comes to at Gmail.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Steps {
    set: Flags,
    clear: Flags,
    /// Labels put on and taken off.
    add: Vec<Vec<u8>>,
    remove: Vec<Vec<u8>>,
    /// The folder a message is moved into, Trash or Spam.
    into: Option<Folder>,
    /// Whether a message in Trash or Spam is taken out.
    out: bool,
    /// Whether it is deleted for good.
    forever: bool,
}

impl Steps {
    pub fn of(work: &Work, places: &Places) -> Self {
        let change = match work {
            Work::DeleteForever => return Self { forever: true, ..Self::default() },
            Work::Change(change) => change,
        };
        let mut steps = Self { set: change.set, clear: change.clear, ..Self::default() };
        match &change.refile {
            None => {}
            Some(Refile::Labels { add, remove }) => {
                add.iter().for_each(|mailbox| steps.put(places, mailbox));
                remove.iter().for_each(|mailbox| steps.take(places, mailbox));
            }
            Some(Refile::To(targets)) => {
                targets.iter().for_each(|mailbox| steps.put(places, mailbox));
                let others = places.mailboxes().iter().filter(|mailbox| !targets.contains(&mailbox.id));
                others.for_each(|mailbox| steps.take(places, &mailbox.id));
            }
        }
        steps.remove.retain(|label| !steps.add.contains(label));
        steps.out &= steps.into.is_none();
        steps
    }

    fn put(&mut self, places: &Places, mailbox: &RemoteMailboxId) {
        match places.said(mailbox) {
            Some(Said::Label(label)) => self.add.push(label),
            Some(Said::Folder(folder)) => self.into = Some(folder),
            Some(Said::Fixed) | None => {}
        }
    }

    fn take(&mut self, places: &Places, mailbox: &RemoteMailboxId) {
        match places.said(mailbox) {
            Some(Said::Label(label)) => self.remove.push(label),
            Some(Said::Folder(_)) => self.out = true,
            Some(Said::Fixed) | None => {}
        }
    }
}

/// Does what `call` asks of each message it names, folder by folder: the messages it moved, each
/// with its new name. A message named under a UIDVALIDITY that no longer holds, or in a folder
/// Gmail doesn't show, is passed over: the next sync says what became of it. `retried`: the call
/// may have been done in part already.
pub(super) fn perform<D: Dial>(
    link: &mut Link<D>,
    places: &Places,
    call: &Call,
    retried: bool,
) -> Result<Vec<(RemoteRef, RemoteRef)>, ServerError> {
    let steps = Steps::of(&call.work, places);
    let mut by_mailbox: BTreeMap<RemoteMailboxId, Vec<Name>> = BTreeMap::new();
    for name in call.references.iter().filter_map(Name::of) {
        by_mailbox.entry(name.mailbox.clone()).or_default().push(name);
    }
    let mut renamed = Vec::new();
    for (mailbox, names) in by_mailbox {
        let Some(folder) = places.folder(&mailbox) else { continue };
        let selected = match link.select(&mailbox, Choose::AsItWas) {
            Err(ServerError::Refused(_)) => continue,
            selected => selected?,
        };
        let validity = selected.uid_validity;
        let set = UidSet::of(names.iter().filter(|name| name.validity == validity).map(|name| name.uid));
        if set.is_empty() {
            continue;
        }
        let from = Held { folder, mailbox: &mailbox, validity, set };
        if steps.forever {
            delete_forever(link, places, from)?;
            continue;
        }
        store(link, &from.set, Store::Add, steps.set)?;
        store(link, &from.set, Store::Remove, steps.clear)?;
        match (folder, steps.into) {
            (_, Some(into)) if into != folder => {
                labels(link, &from.set, &steps.add, &steps.remove)?;
                let to = places.of_folder(into).ok_or_else(|| unshown(into))?;
                renamed.extend(move_to(link, &mailbox, validity, from.set, to, retried)?);
            }
            (Folder::Trash | Folder::Spam, None) if steps.out => renamed.extend(restore(link, places, from, &steps)?),
            _ => labels(link, &from.set, &steps.add, &steps.remove)?,
        }
    }
    Ok(renamed)
}

/// Messages of one folder a call names: `set` in `mailbox`, chosen under `validity`.
struct Held<'m> {
    folder: Folder,
    mailbox: &'m RemoteMailboxId,
    validity: u32,
    set: UidSet,
}

/// Puts `add` on the messages of `set` in the folder chosen, and takes `remove` off.
fn labels<D: Dial>(link: &mut Link<D>, set: &UidSet, add: &[Vec<u8>], remove: &[Vec<u8>]) -> Result<(), ServerError> {
    link.run(|client| client.uid_store_labels(set, Store::Add, &said(add)))?;
    link.run(|client| client.uid_store_labels(set, Store::Remove, &said(remove)))
}

fn said(labels: &[Vec<u8>]) -> Vec<&[u8]> {
    labels.iter().map(Vec::as_slice).collect()
}

/// Takes the messages of `from`, in Trash or Spam, back into All Mail, with the labels `steps`
/// put on and none it takes off: each with its new name there.
fn restore<D: Dial>(
    link: &mut Link<D>,
    places: &Places,
    from: Held<'_>,
    steps: &Steps,
) -> Result<Vec<(RemoteRef, RemoteRef)>, ServerError> {
    let all_mail = places.of_folder(Folder::All).ok_or_else(|| unshown(Folder::All))?;
    let inbox = places.inbox().ok_or_else(|| ServerError::Garbled("Gmail listed no Inbox.".to_owned()))?;
    let gmail_ids = gmail_ids(link, from.mailbox, &from.set)?;
    let since = uid_next(link, all_mail)?;
    link.select(from.mailbox, Choose::AsItWas)?;
    link.run(|client| client.uid_move(&from.set, inbox.as_str().as_bytes()))?;
    let selected = link.select(all_mail, Choose::Afresh)?;
    let arrived = link.run(|client| client.uid_fetch(&UidSet::starting_at(since), "(UID X-GM-MSGID)", None))?;
    let mut renamed = Vec::new();
    let mut restored = Vec::new();
    for (uid, gmail_id) in gmail_ids {
        let back = arrived.iter().find(|fetch| fetch.gmail_message() == Some(gmail_id)).and_then(|fetch| fetch.uid());
        if let Some(back) = back {
            restored.push(back);
            let old = Name::new(from.mailbox, from.validity, uid).reference();
            renamed.push((old, Name::new(all_mail, selected.uid_validity, back).reference()));
        }
    }
    let inboxed = b"\\Inbox".to_vec();
    let mut remove = steps.remove.clone();
    if !steps.add.contains(&inboxed) {
        remove.push(inboxed);
    }
    labels(link, &UidSet::of(restored), &steps.add, &remove)?;
    Ok(renamed)
}

/// Deletes the messages of `from` for good: those in All Mail moved to Trash first, as Gmail
/// deletes nothing for good elsewhere, then expunged there.
fn delete_forever<D: Dial>(link: &mut Link<D>, places: &Places, from: Held<'_>) -> Result<(), ServerError> {
    if from.folder != Folder::All {
        link.select(from.mailbox, Choose::AsItWas)?;
        return link.run(|client| client.uid_expunge(&from.set));
    }
    let trash = places.of_folder(Folder::Trash).ok_or_else(|| unshown(Folder::Trash))?;
    link.select(from.mailbox, Choose::AsItWas)?;
    let Some(moved) = link.run(|client| client.uid_move(&from.set, trash.as_str().as_bytes()))? else {
        // Gmail didn't say where they went: they stay in Trash, which Gmail empties in 30 days.
        return Ok(());
    };
    let selected = link.select(trash, Choose::Afresh)?;
    if selected.uid_validity == moved.validity {
        let set = UidSet::of(moved.uids.iter().map(|&(_, new)| new));
        link.run(|client| client.uid_expunge(&set))?;
    }
    Ok(())
}

/// Files `source`, the draft `save` uploads, in Gmail's Drafts, flagged as a draft, then deletes
/// the copy it replaces for good: the name it is kept under, in All Mail.
pub(super) fn save_draft<D: Dial>(
    link: &mut Link<D>,
    places: &Places,
    save: &DraftSave,
    source: &[u8],
) -> Result<RemoteRef, ServerError> {
    let lost = || ServerError::Garbled("Gmail kept the draft where Ore can’t find it.".to_owned());
    let all_mail = places.of_folder(Folder::All).ok_or_else(|| unshown(Folder::All))?;
    let message_id = ore_mime::message::HeaderSummary::of_message(source).message_id.ok_or_else(lost)?;
    let since = uid_next(link, all_mail)?;
    let flags = outline::flag_names(save.flags.union(Flags::DRAFT));
    link.run(|client| client.append(save.mailbox.as_str().as_bytes(), &flags, Some(save.stamp.date), source))?;
    let selected = link.select(all_mail, Choose::Afresh)?;
    let filed = message_ids(link, &UidSet::starting_at(since))?;
    let kept = filed.into_iter().filter(|(_, id)| *id == message_id).map(|(uid, _)| uid).max().ok_or_else(lost)?;
    if let Some(replaced) = save.replacing.as_ref().and_then(Name::of) {
        delete_named(link, places, &replaced)?;
    }
    Ok(Name::new(all_mail, selected.uid_validity, kept).reference())
}

/// Deletes the message `name` names for good, passing over one Gmail no longer has.
fn delete_named<D: Dial>(link: &mut Link<D>, places: &Places, name: &Name) -> Result<(), ServerError> {
    let Some(folder) = places.folder(&name.mailbox) else { return Ok(()) };
    let selected = match link.select(&name.mailbox, Choose::AsItWas) {
        Err(ServerError::Refused(_)) => return Ok(()),
        selected => selected?,
    };
    if selected.uid_validity != name.validity {
        return Ok(());
    }
    let from = Held { folder, mailbox: &name.mailbox, validity: name.validity, set: UidSet::of([name.uid]) };
    delete_forever(link, places, from)
}

/// Gmail's id for each message of `set` in `mailbox` (X-GM-MSGID), by UID.
fn gmail_ids<D: Dial>(
    link: &mut Link<D>,
    mailbox: &RemoteMailboxId,
    set: &UidSet,
) -> Result<Vec<(u32, u64)>, ServerError> {
    link.select(mailbox, Choose::AsItWas)?;
    let fetched = link.run(|client| client.uid_fetch(set, "(UID X-GM-MSGID)", None))?;
    Ok(fetched.iter().filter_map(|fetch| Some((fetch.uid()?, fetch.gmail_message()?))).collect())
}

/// The UID `mailbox` gives the next message filed there, as it says now.
fn uid_next<D: Dial>(link: &mut Link<D>, mailbox: &RemoteMailboxId) -> Result<u32, ServerError> {
    let selected = link.select(mailbox, Choose::Afresh)?;
    selected.uid_next.ok_or_else(|| ServerError::Garbled("Gmail didn’t say where new mail starts.".to_owned()))
}

/// What Gmail not showing `folder` over IMAP comes to.
fn unshown(folder: Folder) -> ServerError {
    let name = match folder {
        Folder::All => "All Mail",
        Folder::Trash => "Trash",
        Folder::Spam => "Spam",
    };
    ServerError::Refused(format!(
        "Gmail doesn’t show Ore {name}. In Gmail’s settings, under Labels, turn on “Show in IMAP” for {name}."
    ))
}

#[cfg(test)]
mod tests;
