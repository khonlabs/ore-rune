//! Reading the demo server, as one scope: on from the version a read reached, a batch of changes
//! at a time, or back in time from the oldest message a read listed. A server made with a
//! [`window`](super::DemoServer::window) lists only its newest messages at first, as a big
//! mailbox does; the older ones wait to be read back. Without one, a first read reads everything.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

use ore_core::{
    ChangeSet, Flags, Header, Reading, RemoteRef, ServerError, Standing, Survey, SyncCursor, SyncScope, SyncState,
};

use super::{Kept, Server};

/// How far Ore has read the server: on up to `version`, and back to the message `back_to`, when
/// older ones are yet to be read back. Written `<version>`, or `<version> <second> <name>`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Place {
    pub(super) version: u64,
    back_to: Option<Age>,
}

/// Where a message stands among the rest by when it came, to the second: its name settles a tie.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Age {
    pub(super) second: i64,
    pub(super) reference: RemoteRef,
}

impl Age {
    pub(super) fn of(kept: &Kept) -> Self {
        Self { second: kept.header.received.as_second(), reference: kept.header.reference.clone() }
    }
}

/// How far sync has read the server, by the cursor Ore keeps of it: what of the mail Ore lacks is
/// new mail, sync's to bring, and none of what else the server is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Synced {
    /// Not yet: none of it is new mail.
    Never,
    /// Up to this version: what changed since is new mail.
    To(u64),
    /// From a place this server never gave: sync reads it anew, and all of it is new mail till then.
    Elsewhere,
}

impl Synced {
    /// Whether `kept`, which Ore lacks, is new mail.
    pub(super) fn is_new(self, kept: &Kept) -> bool {
        match self {
            Self::Never => false,
            Self::To(version) => kept.version > version,
            Self::Elsewhere => true,
        }
    }
}

impl Place {
    /// The place `cursor` writes, when this server could have written it.
    pub(super) fn of(cursor: &SyncCursor) -> Result<Self, ServerError> {
        let garbled = || ServerError::Garbled(format!("“{cursor}” isn’t a place in the demo server."));
        let mut fields = cursor.as_str().splitn(3, ' ');
        let version = fields.next().and_then(|version| version.parse().ok()).ok_or_else(garbled)?;
        let back_to = match (fields.next(), fields.next()) {
            (None, None) => None,
            (Some(second), Some(name)) => {
                Some(Age { second: second.parse().map_err(|_| garbled())?, reference: RemoteRef::new(name) })
            }
            _ => return Err(garbled()),
        };
        Ok(Self { version, back_to })
    }

    fn write(&self) -> SyncCursor {
        match &self.back_to {
            None => SyncCursor::new(self.version.to_string()),
            Some(age) => SyncCursor::new(format!("{} {} {}", self.version, age.second, age.reference)),
        }
    }

    /// Whether `kept` is older than what was read back to: it waits to be read back.
    fn holds_back(&self, kept: &Kept) -> bool {
        self.back_to.as_ref().is_some_and(|back_to| Age::of(kept) < *back_to)
    }
}

impl Server {
    /// How far sync has read the server by `cursors`, the account's.
    pub(super) fn synced(&self, cursors: &HashMap<SyncScope, SyncCursor>) -> Result<Synced, ServerError> {
        Ok(match cursors.get(&SyncScope::Account).map(Place::of).transpose()? {
            None => Synced::Never,
            Some(place) if place.version <= self.version => Synced::To(place.version),
            Some(_) => Synced::Elsewhere,
        })
    }

    /// What changed since `state` says Ore read the server. A place past its last version, one a
    /// server started afresh has never given, resets the scope and reads it anew.
    pub(super) fn sync(&self, state: &SyncState) -> Result<ChangeSet, ServerError> {
        let place = state.progress.cursor.as_ref().map(Place::of).transpose()?;
        Ok(match place {
            Some(place) if place.version <= self.version => self.read_on(place, &state.known, false),
            stale => self.first_read(&state.known, stale.is_some()),
        })
    }

    /// The newest batch of the messages older than the oldest `state` says Ore read back to.
    pub(super) fn older(&self, state: &SyncState) -> Result<ChangeSet, ServerError> {
        let mut changes = ChangeSet::older(SyncScope::Account);
        let place = match state.progress.cursor.as_ref().map(Place::of).transpose()? {
            Some(place) if place.version <= self.version => place,
            // Never read, or from a place this server never gave: the next sync reads it anew.
            _ => return Ok(changes),
        };
        let Some(back_to) = &place.back_to else {
            changes.reached_end = true;
            return Ok(changes);
        };
        let mut older: Vec<&Kept> = self.messages.values().filter(|kept| Age::of(kept) < *back_to).collect();
        older.sort_unstable_by_key(|kept| Reverse(Age::of(kept)));
        let rest = older.split_off(self.batch.min(older.len()));
        let back_to = if rest.is_empty() { None } else { older.last().map(|kept| Age::of(kept)) };
        changes.upserts = older.into_iter().map(|kept| kept.header.clone()).collect();
        changes.reached_end = back_to.is_none();
        changes.cursor = Some(Place { version: place.version, back_to }.write());
        Ok(changes)
    }

    /// How every message stands, and which of them `state` says Ore lacks and should have.
    pub(super) fn survey(&self, state: &SyncState) -> Result<Survey, ServerError> {
        let standing = |header: &Header| Standing {
            mailboxes: header.mailboxes.clone(),
            flags: header.flags,
            category: Some(header.category),
        };
        let standings = self.messages.iter().map(|(name, kept)| (name.clone(), standing(&kept.header))).collect();
        let place = state.progress.cursor.as_ref().map(Place::of).transpose()?;
        let Some(place) = place.filter(|place| place.version <= self.version) else {
            // Yet to be read, or to be read anew: what Ore lacks is on its way.
            return Ok(Survey { standings, ..Survey::default() });
        };
        let is_lacking = |kept: &&Kept| {
            let header = &kept.header;
            let shown = !place.holds_back(kept) || header.flags.contains(Flags::FLAGGED);
            shown && !state.known.contains(&header.reference)
        };
        let mut lacking: Vec<&Kept> = self.messages.values().filter(is_lacking).collect();
        lacking.sort_unstable_by_key(|kept| Reverse(Age::of(kept)));
        let lacking = lacking.into_iter().map(|kept| kept.header.reference.clone()).collect();
        Ok(Survey { standings, lacking, ..Survey::default() })
    }

    /// The server read for the first time, or anew after a `reset`: everything, from the first
    /// change on, or only the newest messages a window lets through, in one change set.
    fn first_read(&self, known: &HashSet<RemoteRef>, reset: bool) -> ChangeSet {
        let Some(window) = self.window else {
            return self.read_on(Place { version: 0, back_to: None }, known, reset);
        };
        let mut newest: Vec<&Kept> = self.messages.values().collect();
        newest.sort_unstable_by_key(|kept| Reverse(Age::of(kept)));
        let older = newest.split_off(window.min(newest.len()));
        let back_to = if older.is_empty() { None } else { newest.last().map(|kept| Age::of(kept)) };
        let mut changes = ChangeSet { reset, ..ChangeSet::new(SyncScope::Account) };
        changes.upserts = newest.into_iter().map(|kept| kept.header.clone()).collect();
        changes.vanished = self.gone(known, reset);
        changes.reached_end = back_to.is_none();
        changes.cursor = Some(Place { version: self.version, back_to }.write());
        changes
    }

    /// The changes after `place`, given what `known` the scope holds here: a message older than
    /// what was read back to is passed over, to come when it is read back.
    fn read_on(&self, place: Place, known: &HashSet<RemoteRef>, reset: bool) -> ChangeSet {
        let mut changes = ChangeSet { reset, ..ChangeSet::new(SyncScope::Account) };
        let since = place.version;
        let mut read = since;
        for (version, reference) in self.changed.range(since + 1..).take(self.batch) {
            if let Some(kept) = self.messages.get(reference)
                && (known.contains(reference) || !place.holds_back(kept))
            {
                changes.upserts.push(kept.header.clone());
            }
            read = *version;
        }
        let more = self.changed.range(read + 1..).next().is_some();
        changes.reading = Reading::On { more };
        if !more {
            // Read to the end: what Ore holds that the server doesn't has gone.
            changes.vanished = self.gone(known, reset);
            read = self.version;
            changes.reached_end = place.back_to.is_none();
        }
        if read != since || changes.reset {
            changes.cursor = Some(Place { version: read, ..place }.write());
        }
        changes
    }

    /// What `known` holds that the server no longer has, in order: nothing after a `reset`, which
    /// forgets all it held.
    fn gone(&self, known: &HashSet<RemoteRef>, reset: bool) -> Vec<RemoteRef> {
        if reset {
            return Vec::new();
        }
        let mut gone: Vec<RemoteRef> =
            known.iter().filter(|reference| !self.messages.contains_key(*reference)).cloned().collect();
        gone.sort_unstable();
        gone
    }
}

#[cfg(test)]
mod tests;
