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
//! may have been, and the message is in doubt.
//!
//! Now and then a server is asked how all its mail stands ([`Survey`]), for what went astray in any
//! way no one thought of: each message it has otherwise than here is in doubt too. A survey is read
//! while the mail goes on changing, so it settles nothing itself.
//!
//! A message in doubt is read again in its turn with sync, once its server has been asked and sent
//! all that is due ([`requests`](super::requests)), and stands here as the server then says.
//! Doubts are kept in memory alone: most are settled in moments, and a survey finds any lost.

use jiff::{SignedDuration, Timestamp};

use super::journal::NameKey;
use super::sync::Names;
use crate::request::{Effect, Event, step};
use crate::{
    AccountId, ChangeSet, Cursors, Flags, MailStore, MessageId, Outcome, RemoteRef, ServerCopy, Stage, Standing,
    StoreError, Survey, SyncCursor, SyncScope, SyncState,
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
    /// A search brought it, asked while `scope` was read up to `as_of` (none while it hadn't been
    /// read at all), and the scope hasn't been read on since it came.
    Beside { scope: SyncScope, as_of: Option<SyncCursor> },
    /// Something may have changed of it unseen: its server is asked for it again.
    Due(Stage),
}

impl MailStore {
    /// Keeps what a search of `account`'s server found that Ore lacks, asked while sync had read
    /// each scope up to `cursors`: the messages new here. What came here meanwhile stays as it is,
    /// sync's word on it being the later one. A change set naming a mailbox the server hasn't listed
    /// is refused, as a sync's is: the ones before it stay kept.
    pub(super) fn take_found(
        &mut self,
        account: AccountId,
        cursors: &Cursors,
        found: Vec<ChangeSet>,
    ) -> Result<Vec<MessageId>, StoreError> {
        let mut inserted = Vec::new();
        for mut changes in found {
            changes.upserts.retain(|header| self.servers.named(account, &header.reference).is_none());
            let references: Vec<RemoteRef> = changes.upserts.iter().map(|header| header.reference.clone()).collect();
            let beside = Doubt::Beside { as_of: cursors.get(&changes.scope).cloned(), scope: changes.scope.clone() };
            inserted.extend(self.apply_changes(account, changes)?.inserted);
            for reference in references {
                if self.servers.named(account, &reference).is_some() {
                    self.servers.doubts.insert((account, reference), beside.clone());
                }
            }
        }
        Ok(inserted)
    }

    /// What the sync of `account`'s `scope` that is asked at `now` starts from
    /// ([`sync_state`](Self::sync_state)). It goes knowing every message here: those a search
    /// brought into the scope are sync's from here on, and those it may have missed something of
    /// are due to be read again.
    pub fn read_on(&mut self, account: AccountId, scope: &SyncScope, now: Timestamp) -> SyncState {
        let state = self.sync_state(account, scope);
        self.servers.doubts.retain(|(of, _), doubt| match doubt {
            Doubt::Beside { scope: beside, as_of } if *of == account && beside == scope => {
                let nothing_missed = as_of.is_some() && *as_of == state.progress.cursor;
                *doubt = Doubt::Due(Stage::first(now));
                !nothing_missed
            }
            _ => true,
        });
        state
    }

    /// Doubts each of `account`'s messages that stands otherwise in `survey` than here, or isn't in
    /// it, at `now`: how many. Mail the server has that Ore lacks is left to sync and to reading
    /// back: some was deleted for good here, and is in the server's Trash.
    pub fn doubt_unlike(&mut self, account: AccountId, survey: &Survey, now: Timestamp) -> usize {
        let names = Names::of(self, account);
        let unlike: Vec<RemoteRef> = self
            .servers
            .of(account)
            .filter(|(id, copy)| {
                let alike = survey.get(&copy.reference).is_some_and(|there| self.stands_as(*id, copy, there, &names));
                !alike && !self.is_uploading(*id)
            })
            .map(|(_, copy)| copy.reference.clone())
            .collect();
        let count = unlike.len();
        let turns = std::iter::successors(Some(now), |turn| Some(*turn + APART));
        for (reference, turn) in unlike.into_iter().zip(turns.flat_map(|turn| std::iter::repeat_n(turn, AT_ONCE))) {
            let doubt = self.servers.doubts.entry((account, reference)).or_insert(Doubt::Due(Stage::first(turn)));
            if let Doubt::Beside { .. } = doubt {
                *doubt = Doubt::Due(Stage::first(turn));
            }
        }
        count
    }

    /// Whether message `id`, whose copy on its server is `copy` as far as Ore knows, stands `there`.
    fn stands_as(&self, id: MessageId, copy: &ServerCopy, there: &Standing, names: &Names) -> bool {
        // A draft written here is in no category but its own.
        let sorted = self.drafts.contains_key(&id)
            || self.messages.get(&id).is_some_and(|message| message.category == there.category);
        sorted
            && copy.flags.intersection(SURVEYED) == there.flags.intersection(SURVEYED)
            && names.filing(&there.mailboxes).is_ok_and(|filed| filed == copy.mailboxes)
    }

    /// Hands out messages of `account` its server is to be asked for again at `now`, by their names
    /// there, no more than are read at once: each once, until it is answered
    /// ([`answer_doubtful`](Self::answer_doubtful)).
    pub fn claim_doubtful(&mut self, account: AccountId, now: Timestamp) -> Vec<RemoteRef> {
        let keys: Vec<NameKey> = self.doubtful_of(account).map(|(key, _)| key.clone()).collect();
        let mut claimed = Vec::new();
        for key in keys {
            if self.servers.named(account, &key.1).is_none() {
                self.servers.doubts.remove(&key);
            } else if claimed.len() < AT_ONCE
                && let Some(Doubt::Due(stage)) = self.servers.doubts.get_mut(&key)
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
            let Some(Doubt::Due(stage)) = self.servers.doubts.get_mut(&key) else { continue };
            match outcome {
                Outcome::Later => {
                    step(stage, Event::Later(now));
                }
                Outcome::Done { .. } | Outcome::Refused => {
                    self.servers.doubts.remove(&key);
                }
            }
        }
    }

    /// `account`'s messages in doubt, each with where asking for it again stands.
    pub(super) fn doubtful_of(&self, account: AccountId) -> impl Iterator<Item = (&NameKey, &Stage)> {
        self.servers.doubts.iter().filter(move |(key, _)| key.0 == account).filter_map(|(key, doubt)| match doubt {
            Doubt::Beside { .. } => None,
            Doubt::Due(stage) => Some((key, stage)),
        })
    }

    /// Has `account`'s messages in doubt that wait for a later try asked for at `now`. Those yet to
    /// be asked for keep their turn.
    pub(super) fn hurry_doubtful(&mut self, account: AccountId, now: Timestamp) {
        for ((of, _), doubt) in &mut self.servers.doubts {
            if let Doubt::Due(stage) = doubt
                && *of == account
                && stage.tries() > 0
            {
                step(stage, Event::Hurry(now));
            }
        }
    }
}

#[cfg(test)]
mod tests;
