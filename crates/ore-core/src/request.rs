//! Changes made here on their way to each account's server. A message read, flagged or filed here
//! shows so at once; its server is asked a moment later ([`HOLD`]), so a change taken back at once
//! never reaches it. Whoever talks to the server takes what is due as [`Call`]s and answers each
//! with an [`Outcome`] ([`MailStore::claim`](crate::MailStore::claim),
//! [`MailStore::answer`](crate::MailStore::answer)).
//!
//! A synced message has at most one change on its way at a time: once asked, a change is exactly
//! what the server was asked, until it answers. What changes here meanwhile waits behind it, as
//! one change from where the server will then stand. A change the server refuses is dropped, and
//! the message shows again what the server has, with what still waits made over it.
//!
//! When each request is asked is one state machine, [`step`]: the store keeps each with its
//! [`Stage`].

use jiff::{SignedDuration, Timestamp};

use crate::retry::wait_after;
use crate::{AccountId, Change, DraftVersion, RemoteMailboxId, RemoteRef};

/// How long a change made here waits before its server is asked: long enough to take it back
/// with Undo at once, and for a run of changes to one message to go as one. The person turning from
/// Ore ends it early ([`MailStore::end_hold`](crate::MailStore::end_hold)).
pub const HOLD: SignedDuration = SignedDuration::from_secs(5);

/// A change a synced message's server is asked to make, and where the asking stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub change: Change,
    pub stage: Stage,
}

/// Where asking a server for something stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// To be asked from `at` on, after `tries` tries that failed for a reason that passes.
    Due { at: Timestamp, tries: u32 },
    /// Asked at `since`, its `tries`th try; the answer not yet come.
    Asked { since: Timestamp, tries: u32 },
}

impl Stage {
    /// Not asked yet, and to be from `at` on.
    pub fn first(at: Timestamp) -> Self {
        Self::Due { at, tries: 0 }
    }

    /// When it is next asked; none while an answer is awaited.
    pub fn due(&self) -> Option<Timestamp> {
        match self {
            Self::Due { at, .. } => Some(*at),
            Self::Asked { .. } => None,
        }
    }

    /// This, to be asked by `latest` where it would be later: no wait is that long, but by a clock set back
    /// since it began.
    pub(crate) fn no_later_than(self, latest: Timestamp) -> Self {
        match self {
            Self::Due { at, tries } => Self::Due { at: at.min(latest), tries },
            asked @ Self::Asked { .. } => asked,
        }
    }

    /// How many times it has been asked.
    pub fn tries(&self) -> u32 {
        match self {
            Self::Due { tries, .. } | Self::Asked { tries, .. } => *tries,
        }
    }

    /// Whether a try whose answer never came may have done it: nothing told Ore that it didn't.
    pub fn may_be_done(&self) -> bool {
        match self {
            Self::Due { tries, .. } => *tries > 0,
            Self::Asked { tries, .. } => *tries > 1,
        }
    }

    /// The stage one saved in this one is in when Ore opens again: a try that was on its way when
    /// Ore closed is asked again at once, as a retry, since it may have reached the server.
    pub fn reopened(self) -> Self {
        match self {
            Self::Asked { since, tries } => Self::Due { at: since, tries },
            due => due,
        }
    }
}

/// How long a message a server keeps in its Trash is remembered as deleted for good here: past the
/// 30 days Gmail keeps it, by when it is gone from there.
const TRASH_KEPT: SignedDuration = SignedDuration::from_hours(45 * 24);

/// Where a message that is gone from here for good stands on its server, which may have it still.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Deletion {
    /// The person deleted it: the server is to be asked to delete it, or is being asked.
    Asked(Stage),
    /// It is a copy of a draft that Ore has no more use for, another having taken its place, or the
    /// draft having been sent or thrown away: the server is to be asked to delete that copy, or is being
    /// asked. `version` is the one Ore last knew of it, where its server changes drafts in place: what
    /// was sent or written on elsewhere since is no copy of Ore's any more, and stays.
    LettingGo { version: Option<DraftVersion>, stage: Stage },
    /// The server did all it lets Ore do at `since`, and keeps the message in its Trash until it
    /// empties that ([`Provider::keeps_deleted`](crate::Provider::keeps_deleted)). It stays gone
    /// here while it is there: the person deleted it.
    Trashed { since: Timestamp },
}

impl Deletion {
    /// To be asked from `at` on, the person having deleted the message.
    pub fn first(at: Timestamp) -> Self {
        Self::Asked(Stage::first(at))
    }

    /// To be asked from `at` on, Ore letting go of the copy of a draft it last knew in `version`.
    pub fn letting_go(version: Option<DraftVersion>, at: Timestamp) -> Self {
        Self::LettingGo { version, stage: Stage::first(at) }
    }

    /// Where asking the server for it stands; none once it did what it lets Ore do.
    pub fn stage(&self) -> Option<&Stage> {
        match self {
            Self::Asked(stage) | Self::LettingGo { stage, .. } => Some(stage),
            Self::Trashed { .. } => None,
        }
    }

    pub(crate) fn stage_mut(&mut self) -> Option<&mut Stage> {
        match self {
            Self::Asked(stage) | Self::LettingGo { stage, .. } => Some(stage),
            Self::Trashed { .. } => None,
        }
    }

    /// What the server is asked for it; none once it did what it lets Ore do.
    pub(crate) fn work(&self) -> Option<Work> {
        match self {
            Self::Asked(_) => Some(Work::DeleteForever),
            Self::LettingGo { version, .. } => Some(Work::LetGo(version.clone())),
            Self::Trashed { .. } => None,
        }
    }

    /// Whether there is nothing more to remember of it at `now`: the server has emptied its Trash
    /// of it.
    pub(crate) fn is_over(&self, now: Timestamp) -> bool {
        matches!(self, Self::Trashed { since } if *since + TRASH_KEPT <= now)
    }

    /// The one saved as this when Ore opens again ([`Stage::reopened`]).
    pub(crate) fn reopened(self) -> Self {
        match self {
            Self::Asked(stage) => Self::Asked(stage.reopened()),
            Self::LettingGo { version, stage } => Self::LettingGo { version, stage: stage.reopened() },
            trashed @ Self::Trashed { .. } => trashed,
        }
    }
}

/// What happens to a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// Whoever talks to the server came for what is due at this time.
    Tick(Timestamp),
    /// The server didn't do it at this time, for a reason that passes: no connection, a server
    /// busy or down. Asked again, later each time.
    Later(Timestamp),
    /// The way to the server is open again at this time: what waited for it is asked at once.
    Hurry(Timestamp),
    /// What is to be asked changed again: unless it was asked already, it waits until this time at
    /// least, so a run of changes goes as one.
    Again(Timestamp),
}

/// What a step asks of whoever keeps the request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Nothing: the event means nothing in the stage it came in.
    None,
    /// Its stage changed; keep it as it now is.
    Changed,
    /// Ask the server.
    Ask,
}

/// Moves a request in `stage` on by `event`.
pub fn step(stage: &mut Stage, event: Event) -> Effect {
    let next = match (*stage, event) {
        (Stage::Due { at, tries }, Event::Tick(now)) if at <= now => Stage::Asked { since: now, tries: tries + 1 },
        (Stage::Asked { tries, .. }, Event::Later(now)) => Stage::Due { at: now + wait_after(tries), tries },
        (Stage::Due { at, tries }, Event::Hurry(now)) if at > now => Stage::Due { at: now, tries },
        (Stage::Due { at, tries }, Event::Again(until)) if at < until => Stage::Due { at: until, tries },
        _ => return Effect::None,
    };
    let effect = if matches!(next, Stage::Asked { .. }) { Effect::Ask } else { Effect::Changed };
    *stage = next;
    effect
}

/// One thing to ask an account's server, of each message it names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    pub account: AccountId,
    pub work: Work,
    /// The messages, by their names on the server.
    pub references: Vec<RemoteRef>,
    /// The mailbox the server last said they are in, for a call that files them elsewhere on a server
    /// that would from wherever they have come to lie, as Outlook does, whose names outlive moves: one
    /// it has elsewhere now was filed or thrown away there since, and isn't to be fetched from there
    /// unseen. None for any other.
    pub from: Option<RemoteMailboxId>,
    /// Which try this is. Past the first, the server may have done it already: what is asked
    /// again is to be checked first where doing it twice isn't the same as once (an IMAP move
    /// whose message has gone from where it was).
    pub tries: u32,
}

/// What a call asks of the server.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Work {
    /// Change each message's flags and filing so.
    Change(Change<RemoteMailboxId>),
    /// Delete each message for good, whatever it is by now: the person asked for it.
    DeleteForever,
    /// Let go of each copy of a draft: delete it if it is a draft still, saying what it said in this
    /// version, where the server changes drafts in place. Any other was sent or written on elsewhere, and
    /// is left as it is. Without a version, being a draft is all that is known to hold it to.
    LetGo(Option<DraftVersion>),
}

impl Work {
    /// Whether it deletes the messages, which are gone from here already.
    pub fn deletes(&self) -> bool {
        match self {
            Self::DeleteForever | Self::LetGo(_) => true,
            Self::Change(_) => false,
        }
    }
}

/// What became of the messages of a call: of all it names, whoever asked it having told those apart
/// that something else became of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The server did it. A message it gave a new name to, as an IMAP move does, is called so from now
    /// on: each pair is a name the call gave and the message's new one.
    Done { renamed: Vec<(RemoteRef, RemoteRef)> },
    /// The server has them no more: they go from here as those a sync says vanished do.
    Gone,
    /// It didn't, for a reason that passes: asked again, later each time.
    Later,
    /// It didn't, as they were changed elsewhere since Ore last heard of them. Filed in another mailbox
    /// than Ore had them, they are asked again later, for where they are then; copies of drafts to be let
    /// go of are such no more, and are let be, to be read again from the server.
    Elsewhere,
    /// It won't, ever. A change is dropped, and its messages show again what the server has; a
    /// message to delete for good is let be, and is to be read again from the server, which keeps
    /// it.
    Refused,
}

#[cfg(test)]
mod tests;
