//! Moving Gmail's messages where a change isn't done once they have moved: out of Trash and Spam,
//! to be labelled in All Mail, and into Trash, to be deleted there.
//!
//! A message moved has a new UID, found by Gmail's id for it (X-GM-MSGID) among those the folder it
//! went to gave since. Its old name says nothing any more, so a connection lost after the move
//! would leave the next try nothing to go by: the session keeps each message's id from before it
//! moves until the call is done ([`Underway`]). Gmail may show one where it went a moment after it
//! moved, and then the next try finds it so too. A session begun since, once Ore restarted, has no
//! ids, and can only say that it can't tell ([`Astray::Unknown`]).

use std::collections::HashMap;

use ore_core::{RemoteMailboxId, RemoteRef, ServerError};
use ore_imap::UidSet;

use super::super::link::{Choose, Dial, Link};
use super::super::names::Name;
use super::filing::Filings;

/// How many tries look for what Gmail moved or filed and doesn't show where it went: some minutes'
/// worth. By then it isn't late, but gone.
pub(super) const LOOKS: u32 = 5;

/// Messages of one folder a call names: `set` in `mailbox`, chosen under `validity`.
pub(super) struct Held<'m> {
    pub mailbox: &'m RemoteMailboxId,
    pub validity: u32,
    pub set: UidSet,
}

impl Held<'_> {
    pub fn name(&self, uid: u32) -> RemoteRef {
        Name::new(self.mailbox, self.validity, uid).reference()
    }
}

/// What calls not done yet do at Gmail past the point where they can start over.
#[derive(Debug, Default)]
pub(super) struct Underway {
    /// The messages they move, by the name each had before.
    messages: HashMap<RemoteRef, Moving>,
    /// The drafts they file.
    pub drafts: Filings,
}

#[derive(Clone, Copy, Debug)]
struct Moving {
    gmail_id: u64,
    /// The UID the folder it goes to gave new messages from, before it moved.
    since: u32,
    /// Whether it was seen there since.
    seen: bool,
}

/// What became of the messages that were to move.
#[derive(Debug, Default)]
pub(super) struct Carried {
    /// Those that are where they went, by the UID each has there.
    pub landed: UidSet,
    /// Each of those by the name it had, with the one it has now.
    pub renamed: Vec<(RemoteRef, RemoteRef)>,
    /// Why each of the rest isn't.
    pub astray: Vec<Astray>,
}

/// Why a message that was to move isn't where it went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Astray {
    /// It moved, and wasn't seen there yet: Gmail may show it a moment later.
    Unseen,
    /// A try before saw it there, and it has left since.
    Left,
    /// It was gone before it was to move, and nothing here says where to.
    Unknown,
}

impl Underway {
    /// Moves the messages of `from` into `into`, where those a try before moved are already, to be
    /// found in `landing`, which it leaves chosen: what became of them.
    pub fn carry<D: Dial>(
        &mut self,
        link: &mut Link<D>,
        from: &Held<'_>,
        into: &RemoteMailboxId,
        landing: &RemoteMailboxId,
    ) -> Result<Carried, ServerError> {
        link.select(from.mailbox, Choose::AsItWas)?;
        let here = gmail_ids(link, &from.set)?;
        let since = uid_next(link, landing)?;
        for &(uid, gmail_id) in &here {
            // One that a try before may have moved keeps where that try began to look from.
            self.messages.entry(from.name(uid)).or_insert(Moving { gmail_id, since, seen: false });
        }
        link.select(from.mailbox, Choose::AsItWas)?;
        let here = UidSet::of(here.into_iter().map(|(uid, _)| uid));
        link.run(|client| client.uid_move(&here, into.as_str().as_bytes()))?;

        let named: Vec<RemoteRef> = from.set.uids().map(|uid| from.name(uid)).collect();
        let since = named.iter().filter_map(|name| Some(self.messages.get(name)?.since)).min().unwrap_or(since);
        let validity = link.select(landing, Choose::Afresh)?.uid_validity;
        let arrived: HashMap<u64, u32> =
            gmail_ids(link, &UidSet::starting_at(since))?.into_iter().map(|(uid, gmail_id)| (gmail_id, uid)).collect();
        let mut carried = Carried::default();
        let mut landed = Vec::new();
        for name in named {
            let Some(moving) = self.messages.get_mut(&name) else {
                carried.astray.push(Astray::Unknown);
                continue;
            };
            if let Some(&uid) = arrived.get(&moving.gmail_id) {
                moving.seen = true;
                landed.push(uid);
                carried.renamed.push((name, Name::new(landing, validity, uid).reference()));
            } else {
                carried.astray.push(if moving.seen { Astray::Left } else { Astray::Unseen });
            }
        }
        carried.landed = UidSet::of(landed);
        Ok(carried)
    }

    /// Lets go of the messages `references` name, the call that moved them done.
    pub fn done(&mut self, references: &[RemoteRef]) {
        for reference in references {
            self.messages.remove(reference);
        }
    }
}

/// Gmail's id for each message of `set` in the folder chosen (X-GM-MSGID), by UID.
fn gmail_ids<D: Dial>(link: &mut Link<D>, set: &UidSet) -> Result<Vec<(u32, u64)>, ServerError> {
    let fetched = link.run(|client| client.uid_fetch(set, "(UID X-GM-MSGID)", None))?;
    Ok(fetched.iter().filter_map(|fetch| Some((fetch.uid()?, fetch.gmail_message()?))).collect())
}

/// The UID `mailbox` gives the next message filed there, as it says now.
pub(super) fn uid_next<D: Dial>(link: &mut Link<D>, mailbox: &RemoteMailboxId) -> Result<u32, ServerError> {
    let selected = link.select(mailbox, Choose::Afresh)?;
    selected.uid_next.ok_or_else(|| ServerError::Garbled("Gmail didn’t say where new mail starts.".to_owned()))
}
