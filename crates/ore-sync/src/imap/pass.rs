//! A mailbox as one pass of a sync reads it, on a server of folders and on Gmail's alike. The pass
//! begins by asking once what the mailbox has: of what Ore holds of it, and of all that came since
//! the oldest message it was read back to. That says both what is new, to be listed a batch at a
//! time, and, once all of it is, what the mailbox has against what Ore holds ([`Pass::recheck`]).

use std::collections::{HashMap, HashSet};

use ore_core::{ChangeSet, Header, Known, Progress, RemoteMailboxId, RemoteRef, ServerError, SyncCursor, SyncState};
use ore_imap::{Fetch, Selected, UidSet};

use super::link::{Choose, Dial, Link};
use super::names::{Cursor, ModSeqs, Name};
use super::reading::{BATCH, matching, there};

/// How many of a mailbox's newest messages its first read lists, beyond as many as Ore had of it
/// under names that no longer hold: a list's worth several times over. Older ones are read back when
/// asked for.
const FIRST_READ: usize = 200;

/// A mailbox a pass reads.
pub(super) struct Pass {
    pub mailbox: RemoteMailboxId,
    /// What choosing it told, as the pass began.
    pub selected: Selected,
    /// How far it is read: on as the pass lists.
    pub cursor: Cursor,
    /// The UIDs Ore holds of it.
    held: HashSet<u32>,
    /// The UIDs it has of those, and of all mail since the oldest it was read back to: none of one
    /// marked to be deleted.
    present: HashSet<u32>,
}

/// What the end of a pass found.
pub(super) struct Rechecked {
    /// What the server said of the messages Ore holds that may have changed.
    pub fetched: Vec<Fetch>,
    /// All the mailbox has that Ore should have is here, or among what is listed: none the server
    /// wouldn't say what it is.
    pub is_through: bool,
    /// Nothing is left to read of the mailbox until something changes in it.
    pub is_settled: bool,
}

impl Pass {
    /// Begins a pass of `mailbox`, chosen as `selected`, of which Ore holds those of `known` it
    /// names: on from `read`, how far it was read before, or where it wasn't, from its newest mail, of
    /// which it lists enough to find the `sought` messages that are there by other names.
    pub fn begin<D: Dial>(
        link: &mut Link<D>,
        mailbox: RemoteMailboxId,
        selected: Selected,
        read: Option<Cursor>,
        known: &Known,
        sought: usize,
    ) -> Result<Self, ServerError> {
        let validity = selected.uid_validity;
        let held: HashSet<u32> = known
            .iter()
            .filter_map(Name::of)
            .filter(|name| name.is_in(&mailbox, validity))
            .map(|name| name.uid)
            .collect();
        let (cursor, present) = match read {
            Some(mut cursor) => {
                let older = UidSet::of(held.iter().copied().filter(|&uid| uid < cursor.oldest));
                let present = matching(link, &older.and_from(cursor.oldest), "UNDELETED")?;
                cursor.take_new(&present);
                (cursor, present)
            }
            None => {
                let present: HashSet<u32> =
                    link.run(|client| client.uid_search("UNDELETED"))?.uids.into_iter().collect();
                (first(validity, &present, FIRST_READ + sought), present)
            }
        };
        Ok(Self { mailbox, selected, cursor, held, present })
    }

    /// Whether `name` is of a message of the mailbox, as it is numbered now.
    pub fn numbers(&self, name: &Name) -> bool {
        name.is_in(&self.mailbox, self.selected.uid_validity)
    }

    /// The name of message `uid` of the mailbox.
    pub fn named(&self, uid: u32) -> RemoteRef {
        Name::new(&self.mailbox, self.selected.uid_validity, uid).reference()
    }

    /// Holds what the search the pass began with found against what the mailbox says of the messages
    /// themselves, where the two don't go together. A server may search an index that trails its mailboxes
    /// (iCloud's), or leave out what it has: a message Ore holds is gone when its flags are said no more,
    /// not when one search passes over it, and one is there still only while they are said.
    pub fn check<D: Dial>(&mut self, link: &mut Link<D>) -> Result<(), ServerError> {
        let missed = UidSet::of(self.held.difference(&self.present).copied());
        self.present.extend(there(link, &missed)?.into_iter().filter(|(_, marked)| !marked).map(|(uid, _)| uid));
        if self.finds_too_much(link)? {
            let is_checked = |uid: &u32| *uid >= self.cursor.oldest || self.held.contains(uid);
            let there = there(link, &UidSet::of(self.present.iter().copied().filter(is_checked)))?;
            self.present = self.present.iter().copied().filter(|uid| there.get(uid) == Some(&false)).collect();
        }
        Ok(())
    }

    /// Whether more messages were found from the oldest the mailbox was read back to than it has from there:
    /// it says how many it has in all, and how many come before that one.
    fn finds_too_much<D: Dial>(&self, link: &mut Link<D>) -> Result<bool, ServerError> {
        let found = || self.present.iter().copied().filter(|&uid| uid >= self.cursor.oldest);
        let Some(oldest) = found().min() else { return Ok(false) };
        let before = if self.cursor.reached_end() {
            0
        } else {
            match link.run(|client| client.uid_fetch(&UidSet::of([oldest]), "(UID)", None)) {
                Ok(said) => match said.first() {
                    Some(said) => said.number.saturating_sub(1),
                    None => return Ok(true),
                },
                Err(ServerError::Refused(_)) => return Ok(false),
                Err(error) => return Err(error),
            }
        };
        Ok(found().count() > self.selected.exists.saturating_sub(before) as usize)
    }

    /// Holds what the mailbox has against what Ore holds of it, into `changes`: the messages gone
    /// from it, and those it has that Ore should have and lacks, as `list` lists them. It was read
    /// past those when the server didn't show them yet, wouldn't say what they are, or had them
    /// marked to be deleted; more than a batch of them waits for the passes after, unless mail is
    /// sought among them. Asks for `items` of the rest, those changed since the cursor read them all
    /// where the server says.
    pub fn recheck<D: Dial>(
        &self,
        link: &mut Link<D>,
        changes: &mut ChangeSet,
        state: &SyncState,
        items: &str,
        list: impl FnOnce(&mut Link<D>, &[u32]) -> Result<Vec<Header>, ServerError>,
    ) -> Result<Rechecked, ServerError> {
        let (there, gone): (Vec<u32>, Vec<u32>) = self.held.iter().partition(|uid| self.present.contains(uid));
        changes.vanished.extend(gone.into_iter().map(|uid| self.named(uid)));
        let listed: HashSet<&RemoteRef> = changes.upserts.iter().map(|header| &header.reference).collect();
        let is_missing = |&uid: &u32| {
            uid >= self.cursor.oldest && !self.held.contains(&uid) && {
                let reference = self.named(uid);
                state.lacks(&reference) && !listed.contains(&reference)
            }
        };
        let mut missing: Vec<u32> = self.present.iter().copied().filter(is_missing).collect();
        missing.sort_unstable();
        let waiting = if state.sought > 0 { 0 } else { missing.len().saturating_sub(BATCH) };
        let missing = missing.split_off(waiting);
        let reread = Reread::of(&self.cursor, &self.selected);
        if missing.is_empty() && reread == Reread::Nothing {
            // A UID given past the newest mail found may be that of mail the server has yet to show.
            let is_settled = self.selected.uid_next.is_none_or(|next| next <= self.cursor.next);
            return Ok(Rechecked { fetched: Vec::new(), is_through: true, is_settled });
        }
        // Another may have been chosen since the pass began.
        link.select(&self.mailbox, Choose::AsItWas)?;
        add_missing(changes, list(link, &missing), &state.progress)?;
        let fetched = reread.fetch(link, &UidSet::of(there), items)?;
        let is_through = waiting == 0 && self.is_said(link, changes, &missing)?;
        Ok(Rechecked { fetched, is_through, is_settled: false })
    }

    /// Whether `changes` lists each of those `uids` names that the mailbox, chosen now, has. One the
    /// server won't say what it is may be any that is sought there.
    pub fn is_said<D: Dial>(&self, link: &mut Link<D>, changes: &ChangeSet, uids: &[u32]) -> Result<bool, ServerError> {
        let listed: HashSet<&RemoteRef> = changes.upserts.iter().map(|header| &header.reference).collect();
        let unsaid = UidSet::of(uids.iter().copied().filter(|&uid| !listed.contains(&self.named(uid))));
        Ok(there(link, &unsaid)?.values().all(|&marked| marked))
    }
}

/// How far a mailbox numbered under `validity` that has `present` is read for the first time: its
/// newest messages, `many` of them, to be listed, and how far back they go.
fn first(validity: u32, present: &HashSet<u32>, many: usize) -> Cursor {
    let mut older: Vec<u32> = present.iter().copied().collect();
    older.sort_unstable();
    let newest = older.split_off(older.len().saturating_sub(many));
    let oldest = match (older.is_empty(), newest.first()) {
        (false, Some(&oldest)) => oldest,
        _ => 1,
    };
    let next = newest.last().map_or(1, |uid| uid.saturating_add(1));
    // Its flags are read whole at the end of the pass.
    Cursor { validity, next, modseq: ModSeqs::default(), oldest, unlisted: newest }
}

/// Adds the messages a mailbox had that Ore was `missing`, listed, to `changes`. There already as
/// the mailbox was read past them, they didn't come as those listed beside them did, whose UIDs are
/// new: of them came only those received since the scope was first read up to the present.
fn add_missing(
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

/// What the end of a pass reads again of the messages a mailbox holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reread {
    /// Nothing: nothing changed in the mailbox since every change was read (CONDSTORE).
    Nothing,
    /// What changed since this mod-sequence (CONDSTORE).
    ChangedSince(u64),
    /// All of it: the server keeps no mod-sequences, or none were read yet.
    All,
}

impl Reread {
    /// What to read again of a mailbox `selected` now, last read as far as `cursor`.
    fn of(cursor: &Cursor, selected: &Selected) -> Self {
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
    fn fetch<D: Dial>(self, link: &mut Link<D>, uids: &UidSet, items: &str) -> Result<Vec<Fetch>, ServerError> {
        let since = match self {
            Self::Nothing => return Ok(Vec::new()),
            Self::ChangedSince(since) => Some(since),
            Self::All => None,
        };
        match link.run(|client| client.uid_fetch(uids, items, since)) {
            // One that won't say what changed may say it all.
            Err(ServerError::Refused(_)) if since.is_some() => link.run(|client| client.uid_fetch(uids, items, None)),
            fetched => fetched,
        }
    }
}

/// The mailboxes a pass left nothing to read in ([`Rechecked::is_settled`]). One that stands as it
/// did then has had nothing change since: its server counts every change (CONDSTORE), so choosing
/// it is all it takes to know. A server may count wrong, or show a change long after it counted it:
/// every so often, and whenever Ore opens, the mailbox is read through all the same.
#[derive(Default)]
pub(super) struct Settled(HashMap<RemoteMailboxId, Left>);

/// A mailbox as a pass left it.
struct Left {
    /// What choosing it told as the pass began.
    selected: Selected,
    cursor: SyncCursor,
    /// How often it was passed over since.
    passed_over: u32,
}

/// The most often in a row a mailbox is passed over: about an hour's worth of passes.
const PASSED_OVER: u32 = 11;

impl Settled {
    /// Whether `mailbox`, `selected` now, is to be passed over: nothing is left to read of it past
    /// where `state` has it read to, and no mail is sought there. One Ore moved there without hearing its
    /// new name may be there under that, or not at all, as one deleted elsewhere before it could be moved:
    /// only reading the mailbox tells.
    pub fn passes_over(&mut self, mailbox: &RemoteMailboxId, selected: &Selected, state: &SyncState) -> bool {
        let Some(left) = self.0.get_mut(mailbox) else { return false };
        left.passed_over += 1;
        left.selected == *selected
            && Some(&left.cursor) == state.progress.cursor.as_ref()
            && left.passed_over <= PASSED_OVER
            && state.sought == 0
    }

    /// `pass` left nothing to read.
    pub fn add(&mut self, pass: Pass) {
        let cursor = pass.cursor.write();
        self.0.insert(pass.mailbox, Left { selected: pass.selected, cursor, passed_over: 0 });
    }
}

#[cfg(test)]
mod tests;
