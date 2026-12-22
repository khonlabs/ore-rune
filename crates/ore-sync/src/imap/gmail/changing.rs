//! Changing what Gmail keeps over IMAP: flags set and cleared, labels put on and taken off, mail
//! moved into Trash and Spam and out of them, deleted for good, and drafts.
//!
//! A message in All Mail is filed by its labels (X-GM-LABELS); moved into Trash or Spam, it
//! leaves All Mail for that folder, and takes the name it has there. One taken out of Trash or
//! Spam is moved to the Inbox, the one way back Gmail gives, and comes back into All Mail under a
//! new UID; the labels the change puts on follow, and the Inbox comes off again when the change
//! didn't put it there. Deleting for good is Gmail's own way: the message moved to Trash, then
//! expunged there. Both go on once the message has moved, so a try cut short there is finished by
//! the next, which finds the message where it went ([`moving`](super::moving)), and so is one whose
//! message Gmail moved and doesn't show there yet. One that can't tell where that is refuses the
//! call, rather than say it was done.
//!
//! A draft is filed in Gmail's Drafts ([`filing`](super::filing)), and the copy it replaces deleted
//! for good.

use std::collections::BTreeMap;

use ore_core::{Call, DraftSave, Flags, Refile, RemoteMailboxId, RemoteRef, ServerError, Work};
use ore_imap::{Store, UidSet};

use super::super::changing::{Copies, move_to, store};
use super::super::link::{Choose, Dial, Link};
use super::super::names::Name;
use super::moving::{Astray, Carried, Held, LOOKS, Underway};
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
/// Gmail doesn't show, is passed over: the next sync says what became of it. One in a folder Gmail
/// shows and won't open refuses the call. `retried`: the call may have been done in part already,
/// the messages it moved then `underway` when this session moved them. What Gmail moved and doesn't
/// show where it went yet is looked for again by the next tries.
pub(super) fn perform<D: Dial>(
    link: &mut Link<D>,
    places: &Places,
    underway: &mut Underway,
    call: &Call,
    retried: bool,
) -> Result<Vec<(RemoteRef, RemoteRef)>, ServerError> {
    let steps = Steps::of(&call.work, places);
    let mut by_mailbox: BTreeMap<RemoteMailboxId, Vec<Name>> = BTreeMap::new();
    for name in call.references.iter().filter_map(Name::of) {
        by_mailbox.entry(name.mailbox.clone()).or_default().push(name);
    }
    let mut copies = Copies::of(retried);
    let mut renamed = Vec::new();
    let mut astray = Vec::new();
    for (mailbox, names) in by_mailbox {
        let Some(folder) = places.folder(&mailbox) else { continue };
        let Some(selected) = link.open(&mailbox, Choose::AsItWas)? else { continue };
        let validity = selected.uid_validity;
        let set = UidSet::of(names.iter().filter(|name| name.validity == validity).map(|name| name.uid));
        if set.is_empty() {
            continue;
        }
        let from = Held { mailbox: &mailbox, validity, set };
        if steps.forever {
            if folder == Folder::All {
                astray.extend(delete_through_trash(link, places, underway, &from)?.astray);
            } else {
                link.run(|client| client.uid_expunge(&from.set))?;
            }
            continue;
        }
        store(link, &from.set, Store::Add, steps.set)?;
        store(link, &from.set, Store::Remove, steps.clear)?;
        match (folder, steps.into) {
            (_, Some(into)) if into != folder => {
                labels(link, &from.set, &steps.add, &steps.remove)?;
                let to = places.of_folder(into).ok_or_else(|| into.unshown())?;
                renamed.extend(move_to(link, &mailbox, validity, from.set, to, &mut copies)?);
            }
            (Folder::Trash | Folder::Spam, None) if steps.out => {
                let carried = restore(link, places, underway, &from, &steps)?;
                astray.extend(carried.astray);
                renamed.extend(carried.renamed);
            }
            _ => labels(link, &from.set, &steps.add, &steps.remove)?,
        }
    }
    astray.retain(|astray| match astray {
        Astray::Unseen => true,
        // Seen in Trash, to be deleted there, it was.
        Astray::Left => !steps.forever,
        // Gone before the first try, it went by itself; before a later one, the try before may have
        // moved it.
        Astray::Unknown => retried,
    });
    if astray.contains(&Astray::Unseen) && call.tries < LOOKS {
        return Err(ServerError::Unavailable("Gmail moved the mail, and doesn’t show where to yet.".to_owned()));
    }
    underway.done(&call.references);
    if astray.is_empty() {
        Ok(renamed)
    } else {
        Err(ServerError::Refused("Ore can’t tell whether Gmail finished moving the mail.".to_owned()))
    }
}

/// Puts `add` on the messages of `set` in the folder chosen, and takes `remove` off.
fn labels<D: Dial>(link: &mut Link<D>, set: &UidSet, add: &[Vec<u8>], remove: &[Vec<u8>]) -> Result<(), ServerError> {
    link.run(|client| client.uid_store_labels(set, Store::Add, &said(add)))?;
    link.run(|client| client.uid_store_labels(set, Store::Remove, &said(remove)))
}

fn said(labels: &[Vec<u8>]) -> Vec<&[u8]> {
    labels.iter().map(Vec::as_slice).collect()
}

/// Takes the messages of `from`, in Trash or Spam, back into All Mail, with the labels `steps` puts
/// on and none it takes off: what became of them, those back in All Mail labelled.
fn restore<D: Dial>(
    link: &mut Link<D>,
    places: &Places,
    underway: &mut Underway,
    from: &Held<'_>,
    steps: &Steps,
) -> Result<Carried, ServerError> {
    let all_mail = places.of_folder(Folder::All).ok_or_else(|| Folder::All.unshown())?;
    let inbox = places.inbox().ok_or_else(|| ServerError::Garbled("Gmail listed no Inbox.".to_owned()))?;
    let carried = underway.carry(link, from, inbox, all_mail)?;
    let inboxed = b"\\Inbox".to_vec();
    let mut remove = steps.remove.clone();
    if !steps.add.contains(&inboxed) {
        remove.push(inboxed);
    }
    labels(link, &carried.landed, &steps.add, &remove)?;
    Ok(carried)
}

/// Deletes the messages of `from`, in All Mail, for good: moved to Trash first, as Gmail deletes
/// nothing for good elsewhere, then expunged there. What became of them, those in Trash deleted.
fn delete_through_trash<D: Dial>(
    link: &mut Link<D>,
    places: &Places,
    underway: &mut Underway,
    from: &Held<'_>,
) -> Result<Carried, ServerError> {
    let trash = places.of_folder(Folder::Trash).ok_or_else(|| Folder::Trash.unshown())?;
    let carried = underway.carry(link, from, trash, trash)?;
    link.run(|client| client.uid_expunge(&carried.landed))?;
    Ok(carried)
}

/// Files `source`, the draft `save` uploads, in Gmail's Drafts, then deletes the copy it replaces for
/// good: the name it is kept under, in All Mail. One a try before may have filed (`again`) is filed
/// only if it wasn't.
pub(super) fn save_draft<D: Dial>(
    link: &mut Link<D>,
    places: &Places,
    underway: &mut Underway,
    save: &DraftSave,
    source: &[u8],
    again: bool,
) -> Result<RemoteRef, ServerError> {
    let all_mail = places.of_folder(Folder::All).ok_or_else(|| Folder::All.unshown())?;
    let kept = underway.drafts.file(link, all_mail, save, source, again)?;
    // Sync may have found the copy a try before left, and named it as the one to replace.
    let replaced = save.replacing.as_ref().and_then(Name::of).filter(|replaced| *replaced != kept);
    if let Some(replaced) = replaced {
        delete_named(link, places, underway, &replaced)?;
    }
    Ok(kept.reference())
}

/// Deletes the message `name` names for good, passing over one Gmail no longer has.
fn delete_named<D: Dial>(
    link: &mut Link<D>,
    places: &Places,
    underway: &mut Underway,
    name: &Name,
) -> Result<(), ServerError> {
    let Some(folder) = places.folder(&name.mailbox) else { return Ok(()) };
    let selected = link.open(&name.mailbox, Choose::AsItWas)?;
    if selected.is_none_or(|selected| selected.uid_validity != name.validity) {
        return Ok(());
    }
    let from = Held { mailbox: &name.mailbox, validity: name.validity, set: UidSet::of([name.uid]) };
    if folder == Folder::All {
        delete_through_trash(link, places, underway, &from)?;
        underway.done(&[name.reference()]);
        return Ok(());
    }
    link.run(|client| client.uid_expunge(&from.set))
}

#[cfg(test)]
mod tests;
