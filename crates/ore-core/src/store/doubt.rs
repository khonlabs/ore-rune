//! Mail that may stand otherwise on its server than here, and is to be read again from it. Sync
//! says what changed since it last read, so whatever it once missed of a message it never says.
//!
//! What a search finds on a server ([`server_search`](crate::server_search),
//! [`thread_search`](crate::thread_search)) comes beside what sync reads, from a worker of its own,
//! and says how each message stood while sync had read its scope up to where it had when the search
//! was asked. Sync passes over what the server says changed of mail Ore lacks. So what changed of a
//! message after the search read it, and before sync knew Ore had it, neither would ever say. Each
//! message a search brings is therefore watched over ([`Doubt::Beside`]) until its scope is next
//! read on, which is the first time sync goes knowing it. Read on from where the search was asked,
//! sync brings whatever changed since, and nothing was missed. Read on from anywhere else, something
//! may have been, and the message is in doubt. So is one here that a list of all its scope holds
//! left out ([`ChangeSet::left_out`]), which may be gone, or have moved while the list was read.
//!
//! Now and then a server is asked how all its mail stands ([`Survey`]), for what went astray in any
//! way no one thought of: each message it has otherwise than here is in doubt too, and so is each
//! that Ore lacks and should have ([`Doubt::Lacking`]). A survey is read while the mail goes on
//! changing, so it settles nothing itself.
//!
//! A message in doubt is read again in its turn with sync, once its server has been asked and sent
//! all that is due ([`requests`](super::requests)), and stands here as the server then says.
//! Doubts are kept in memory alone: most are settled in moments, and a survey finds any lost.

use std::iter;

use jiff::{SignedDuration, Timestamp};

use super::journal::NameKey;
use super::sync::Names;
use crate::request::{Effect, Event, step};
use crate::{
    AccountId, ChangeSet, Cursors, Flags, MailStore, MessageId, Organization, Outcome, RemoteRef, ServerCopy, Stage,
    Standing, StoreError, Survey, SyncCursor, SyncScope, SyncState,
};

/// How many messages in doubt are read again at once: what the person changes meanwhile waits no
/// longer than that takes.
const AT_ONCE: usize = 20;
/// How long after those the next are, when a survey doubts more: a server lets an account ask only
/// so much of it a minute, and what the person does meanwhile needs room in that.
const APART: SignedDuration = SignedDuration::from_secs(30);

/// The flags a survey says of a message; the others a server may not keep.
const SURVEYED: Flags = Flags::SEEN.union(Flags::FLAGGED);

/// Why a message may stand otherwise on its server than here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Doubt {
    /// What a list or a search said of it, beside what sync read of `scope` up to `as_of`: none
    /// where that says nothing of how the message stood, the scope yet to be read, or the message
    /// left out of what was said. The scope hasn't been read on since.
    Beside { scope: SyncScope, as_of: Option<SyncCursor> },
    /// Something may have changed of it unseen: its server is asked for it again.
    Due(Stage),
    /// Ore hasn't got it, though its server has: the server is asked for it, unless sync brings it
    /// first.
    Lacking(Stage),
}

impl Doubt {
    /// Where asking for it again stands; none while nothing says to.
    fn stage(&self) -> Option<&Stage> {
        match self {
            Self::Beside { .. } => None,
            Self::Due(stage) | Self::Lacking(stage) => Some(stage),
        }
    }

    pub(super) fn stage_mut(&mut self) -> Option<&mut Stage> {
        match self {
            Self::Beside { .. } => None,
            Self::Due(stage) | Self::Lacking(stage) => Some(stage),
        }
    }
}

impl MailStore {
    /// Keeps what a search of `account`'s server found that Ore lacks, asked while sync had read
    /// each scope up to `cursors`: the messages new here. What came here meanwhile stays as it is,
    /// sync's word on it being the later one, and what was deleted for good stays gone: the search
    /// may have found it before it went, and sync says if it was put back. A change set naming a mailbox the server hasn't listed
    /// is refused, as a sync's is: the ones before it stay kept.
    pub(super) fn take_found(
        &mut self,
        account: AccountId,
        cursors: &Cursors,
        found: Vec<ChangeSet>,
    ) -> Result<Vec<MessageId>, StoreError> {
        let mut inserted = Vec::new();
        for mut changes in found {
            changes.upserts.retain(|header| {
                let deleted = self.servers.doomed.contains_key(&(account, header.reference.clone()));
                !deleted && self.servers.named(account, &header.reference).is_none()
            });
            let beside = Doubt::Beside { as_of: cursors.get(&changes.scope).cloned(), scope: changes.scope.clone() };
            let names = changes.upserts.iter().map(|header| (account, header.reference.clone()));
            let doubted: Vec<(NameKey, Option<Doubt>)> =
                names.map(|key| (key.clone(), self.servers.doubts.remove(&key))).collect();
            let applied = self.apply_changes(account, changes);
            for (key, before) in doubted {
                let is_here = self.servers.named(account, &key.1).is_some();
                let doubt = match before {
                    // Found lacking, it is read by its name all the same, which tells whether it came:
                    // that a search brought it doesn't.
                    Some(Doubt::Lacking(stage)) if is_here => Some(Doubt::Due(stage)),
                    _ if is_here => Some(beside.clone()),
                    before => before,
                };
                self.servers.doubts.extend(doubt.map(|doubt| (key, doubt)));
            }
            inserted.extend(applied?.inserted);
        }
        Ok(inserted)
    }

    /// What the sync of `account`'s `scope` that is asked at `now` starts from
    /// ([`sync_state`](Self::sync_state)). It goes knowing every message here: those a search
    /// brought into the scope are sync's from here on, and those it may have missed something of
    /// are due to be read again.
    pub fn read_on(&mut self, account: AccountId, scope: &SyncScope, now: Timestamp) -> SyncState {
        let state = self.sync_state(account, scope);
        let mut turns = turns(now);
        let beside = |doubt: &Doubt| match doubt {
            // One of the whole account, where that is read a mailbox at a time, is any of theirs.
            Doubt::Beside { scope: beside, as_of } if beside == scope || *beside == SyncScope::Account => {
                Some(as_of.clone())
            }
            _ => None,
        };
        let doubts = self.servers.doubts.iter().filter(|((of, _), _)| *of == account);
        let due: Vec<(NameKey, Option<SyncCursor>)> =
            doubts.filter_map(|(key, doubt)| Some((key.clone(), beside(doubt)?))).collect();
        for (key, as_of) in due {
            self.servers.doubts.remove(&key);
            if as_of.is_some() && as_of == state.progress.cursor {
                continue;
            }
            let is_here = self.servers.named(account, &key.1).is_some();
            let doubted: fn(Stage) -> Doubt = if is_here { Doubt::Due } else { Doubt::Lacking };
            // One a search brought, gone since, is nothing to ask for.
            if let Some(turn) = turns.next().filter(|_| is_here || as_of.is_none()) {
                self.servers.doubts.insert(key, doubted(Stage::first(turn)));
            }
        }
        state
    }

    /// Doubts `account`'s messages `left_out` of what a sync of `scope` said
    /// ([`ChangeSet::left_out`]): each is due once the scope is next read on.
    pub(super) fn doubt_left_out(&mut self, account: AccountId, scope: &SyncScope, left_out: Vec<RemoteRef>) {
        for reference in left_out {
            self.doubt(account, reference, Doubt::Beside { scope: scope.clone(), as_of: None });
        }
    }

    /// Doubts `account`'s messages filed in no mailbox, at `now`, where each is in one: they lay in
    /// folders gone since, and may have been moved out of them before
    /// ([`replace_mailboxes`](Self::replace_mailboxes)).
    pub fn doubt_unfiled(&mut self, account: AccountId, now: Timestamp) {
        if self.account(account).is_none_or(|account| account.organization != Organization::Folders) {
            return;
        }
        let unfiled = self.servers.of(account).filter(|(_, copy)| copy.mailboxes.is_empty());
        let unfiled: Vec<RemoteRef> = unfiled.filter_map(|(_, copy)| copy.reference.clone()).collect();
        for (reference, turn) in unfiled.into_iter().zip(turns(now)) {
            self.doubt(account, reference, Doubt::Due(Stage::first(turn)));
        }
    }

    /// Doubts `account`'s message its server calls `reference` as `doubt` says, unless its server is
    /// to be asked for it, or being asked, already.
    fn doubt(&mut self, account: AccountId, reference: RemoteRef, doubt: Doubt) {
        let was = self.servers.doubts.entry((account, reference)).or_insert_with(|| doubt.clone());
        if let Doubt::Beside { .. } = was {
            *was = doubt;
        }
    }

    /// Doubts each of `account`'s messages that stands otherwise in `survey` than here, or is gone
    /// by it, and each it says Ore lacks, at `now`: how many. One deleted for good here isn't lacked
    /// while it is in the server's Trash; out of it by the survey, reading it again says whether it
    /// was put back.
    pub fn doubt_unlike(&mut self, account: AccountId, survey: &Survey, now: Timestamp) -> usize {
        let names = Names::of(self, account);
        let lacking: Vec<RemoteRef> = survey
            .lacking
            .iter()
            .filter(|reference| {
                let there = survey.standings.get(reference).and_then(|there| names.filing(&there.mailboxes).ok());
                self.servers.named(account, reference).is_none()
                    && !self.is_doomed(account, reference, &there.unwrap_or_default())
            })
            .cloned()
            .collect();
        let unlike: Vec<RemoteRef> = self
            .servers
            .of(account)
            .filter_map(|(id, copy)| Some((id, copy, copy.reference.as_ref()?)))
            .filter(|(id, copy, name)| {
                let there = survey.standings.get(*name);
                let alike = there.is_some_and(|there| self.stands_as(*id, copy, there, &names));
                !alike && !survey.unsaid.contains(*name) && !self.is_uploading(*id)
            })
            .map(|(_, _, name)| name.clone())
            .collect();
        let count = lacking.len() + unlike.len();
        let lacking = lacking.into_iter().map(|reference| (reference, Doubt::Lacking as fn(Stage) -> Doubt));
        let unlike = unlike.into_iter().map(|reference| (reference, Doubt::Due as fn(Stage) -> Doubt));
        for ((reference, doubted), turn) in lacking.chain(unlike).zip(turns(now)) {
            self.doubt(account, reference, doubted(Stage::first(turn)));
        }
        count
    }

    /// Whether message `id`, whose copy on its server is `copy` as far as Ore knows, stands `there`.
    fn stands_as(&self, id: MessageId, copy: &ServerCopy, there: &Standing, names: &Names) -> bool {
        let is_in = |category| self.messages.get(&id).is_some_and(|message| message.category == category);
        // A draft written here is in no category but its own.
        let sorted = self.drafts.contains_key(&id) || there.category.is_none_or(is_in);
        sorted
            && copy.flags.intersection(SURVEYED) == there.flags.intersection(SURVEYED)
            && names.filing(&there.mailboxes).is_ok_and(|filed| *filed == *copy.mailboxes)
    }

    /// Hands out messages of `account` its server is to be asked for again at `now`, by their names
    /// there, no more than are read at once: each once, until it is answered
    /// ([`answer_doubtful`](Self::answer_doubtful)).
    pub fn claim_doubtful(&mut self, account: AccountId, now: Timestamp) -> Vec<RemoteRef> {
        let keys: Vec<NameKey> = self.doubtful_of(account).map(|(key, _)| key.clone()).collect();
        let mut claimed = Vec::new();
        for key in keys {
            let is_here = self.servers.named(account, &key.1).is_some();
            let Some(doubt) = self.servers.doubts.get_mut(&key) else { continue };
            if is_here == matches!(doubt, Doubt::Lacking(_)) {
                // Gone meanwhile, or brought by sync.
                self.servers.doubts.remove(&key);
            } else if claimed.len() < AT_ONCE
                && let Some(stage) = doubt.stage_mut()
                && step(stage, Event::Tick(now)) == Effect::Ask
            {
                claimed.push(key.1);
            }
        }
        claimed
    }

    /// Takes `outcome` of asking `account`'s server at `now` for the messages it calls by
    /// `references` again, what it said of them having been applied: only those it couldn't say of
    /// for now stay in doubt.
    pub fn answer_doubtful(&mut self, account: AccountId, references: &[RemoteRef], outcome: &Outcome, now: Timestamp) {
        for reference in references {
            let key = (account, reference.clone());
            let Some(stage) = self.servers.doubts.get_mut(&key).and_then(Doubt::stage_mut) else { continue };
            match outcome {
                Outcome::Later | Outcome::Elsewhere => {
                    step(stage, Event::Later(now));
                }
                Outcome::Done { .. } | Outcome::Gone | Outcome::Refused => {
                    self.servers.doubts.remove(&key);
                }
            }
        }
    }

    /// Whether `account`'s message its server calls `reference` is one Ore was found to lack, and is
    /// asking for.
    pub(super) fn is_lacking(&self, account: AccountId, reference: &RemoteRef) -> bool {
        matches!(self.servers.doubts.get(&(account, reference.clone())), Some(Doubt::Lacking(_)))
    }

    /// `account`'s messages in doubt, each with where asking for it again stands.
    pub(super) fn doubtful_of(&self, account: AccountId) -> impl Iterator<Item = (&NameKey, &Stage)> {
        let of = self.servers.doubts.iter().filter(move |(key, _)| key.0 == account);
        of.filter_map(|(key, doubt)| Some((key, doubt.stage()?)))
    }

    /// Has `account`'s messages in doubt that wait for a later try asked for at `now`. Those yet to
    /// be asked for keep their turn.
    pub(super) fn hurry_doubtful(&mut self, account: AccountId, now: Timestamp) {
        for ((of, _), doubt) in &mut self.servers.doubts {
            if *of == account
                && let Some(stage) = doubt.stage_mut()
                && stage.tries() > 0
            {
                step(stage, Event::Hurry(now));
            }
        }
    }
}

/// When each of a number of messages in doubt is read again, from `now` on: as many at once as are
/// asked for at once, the next as long after them as leaves the person room.
fn turns(now: Timestamp) -> impl Iterator<Item = Timestamp> {
    let turns = iter::successors(Some(now), |turn| Some(*turn + APART));
    turns.flat_map(|turn| iter::repeat_n(turn, AT_ONCE))
}

#[cfg(test)]
mod tests;
