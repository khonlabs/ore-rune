//! Mail on its way out. A message sent is held a moment, for the person to take it back, then goes
//! to its account's server; one scheduled waits for the time the person chose, kept while Ore is
//! closed and sent once it opens if that time passed meanwhile. A try that fails for a reason that
//! passes (no connection, a server busy or down) is made again, later each time, or as soon as the
//! way to the server opens again; a message refused for good, or lost on its way with no word of
//! whether it arrived, waits for the person to send it again, change it or throw it away. Word may
//! come yet: once its server lists the copy it keeps in Sent, the message went.
//!
//! What each message goes through is one state machine, [`step`]: the store keeps each message
//! with its [`Phase`], and the app does what each step returns.
//!
//! A message that went from an account whose server keeps no copy of what it sends (SMTP) leaves
//! the outbox as a [`SentCopy`]: Ore files its copy in the server's Sent, asked as each request to
//! a server is ([`Stage`]), until the server has it or never will.

use jiff::Timestamp;

use crate::retry::wait_after;
use crate::{Account, AccountId, Draft, MessageId, OutboxId, RemoteRef, Stage, Stamp};

/// What an interrupted try is said to have run into, when Ore opens again.
const CLOSED_WHILE_SENDING: &str = "Ore closed before the server answered.";

/// A message just started on its way.
const FIRST_TRY: Phase = Phase::Sending { tries: 1, maybe_sent: false };

/// A message the person sent, kept until it has gone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Queued {
    pub id: OutboxId,
    /// The message as the person wrote it: from its account, to the addresses its fields read as.
    pub draft: Draft,
    /// When it was sent, and what its Message-ID is made from: every try sends the same bytes.
    pub stamp: Stamp,
    pub phase: Phase,
}

impl Queued {
    /// The account it goes from.
    pub fn account(&self) -> AccountId {
        self.draft.account
    }

    /// The Message-ID each try hands it over with, from `account`, its own.
    pub fn message_id(&self, account: &Account) -> String {
        self.stamp.message_id(&account.sender(&self.draft.from).email)
    }
}

/// A message that went, whose copy Ore is to file in its account's Sent on the server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SentCopy {
    /// The id it had in the outbox.
    pub id: OutboxId,
    /// The message as the person wrote it, and what it went with: the copy is built from them
    /// again, the same bytes each try sent.
    pub draft: Draft,
    pub stamp: Stamp,
    /// The message filed here in Sent for it, until the server's copy takes that one's place: none
    /// for one an earlier Ore sent.
    pub filed_as: Option<MessageId>,
    /// Where filing it stands.
    pub stage: Stage,
}

impl SentCopy {
    /// The account it went from.
    pub fn account(&self) -> AccountId {
        self.draft.account
    }
}

/// What a server said as it took a message: how the copy it keeps in Sent is known when it comes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receipt {
    /// The Message-ID the message was handed over with. The server may send it under one of its
    /// own instead, as Gmail does.
    pub message_id: String,
    /// The name the server keeps its copy under, where it says.
    pub kept_as: Option<RemoteRef>,
}

/// Where a message in the outbox stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Held until `until`, for the person to take it back.
    Held { until: Timestamp },
    /// Waiting for `at`, the time the person chose for it to go.
    Scheduled { at: Timestamp },
    /// On its way to its account's server: its `tries`th try. `maybe_sent` when a try before it
    /// was never answered.
    Sending { tries: u32, maybe_sent: bool },
    /// Waiting to be tried again at `at`, after `tries` tries that failed for a reason that
    /// passes, the last answered `error`. `maybe_sent` when a try before that was never answered.
    Retrying { at: Timestamp, tries: u32, error: String, maybe_sent: bool },
    /// Not sent, and not tried again until the person asks: after `tries` tries, the last answered
    /// `error`. When `maybe_sent`, the server's answer to one of them never came, so it may have
    /// arrived, whatever was said to those after it; otherwise it certainly didn't.
    Unsent { tries: u32, error: String, maybe_sent: bool },
}

impl Phase {
    /// When it moves on by the clock: the end of its hold, or its next try.
    pub fn due(&self) -> Option<Timestamp> {
        match self {
            Self::Held { until } => Some(*until),
            Self::Scheduled { at } => Some(*at),
            Self::Retrying { at, .. } => Some(*at),
            Self::Sending { .. } | Self::Unsent { .. } => None,
        }
    }

    /// Whether a try failed: it is late, and the person may want to know why.
    pub fn has_failed(&self) -> bool {
        match self {
            Self::Held { .. } | Self::Scheduled { .. } => false,
            Self::Sending { tries, .. } => *tries > 1,
            Self::Retrying { .. } | Self::Unsent { .. } => true,
        }
    }

    /// Whether it may have arrived already: a try of it was never answered.
    pub fn maybe_sent(&self) -> bool {
        match self {
            Self::Held { .. } | Self::Scheduled { .. } => false,
            Self::Sending { maybe_sent, .. } | Self::Retrying { maybe_sent, .. } | Self::Unsent { maybe_sent, .. } => {
                *maybe_sent
            }
        }
    }

    /// Whether the person can have it go now, or take it out of the outbox to change it or throw
    /// it away: its tries failed, or it is scheduled, and it isn't on its way as they ask.
    pub fn takes_requests(&self) -> bool {
        matches!(self, Self::Scheduled { .. } | Self::Retrying { .. } | Self::Unsent { .. })
    }

    /// Whether the person can still take it back, as Undo does: held, or scheduled.
    pub fn can_take_back(&self) -> bool {
        matches!(self, Self::Held { .. } | Self::Scheduled { .. })
    }

    /// The phase a message saved in this one is in when Ore opens again: a try that was on its way
    /// when Ore closed may have reached the server, so it waits for the person, who may not want it
    /// to arrive twice.
    pub fn reopened(self) -> Self {
        match self {
            Self::Sending { tries, .. } => {
                Self::Unsent { tries, error: CLOSED_WHILE_SENDING.to_owned(), maybe_sent: true }
            }
            other => other,
        }
    }
}

/// Why a try failed, as the server or the way to it told.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// Turned back before the server took it, for a reason that passes: no connection, a server
    /// busy or down. Tried again, later each time.
    Later(String),
    /// Refused for good: a recipient the server won't take, a message too large. Sent again only
    /// when the person asks.
    Refused(String),
    /// Lost on its way, the server's answer never coming: it may have arrived. Sent again only when
    /// the person asks, knowing it could arrive twice.
    Uncertain(String),
}

/// What happens to a message in the outbox.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The clock reached this time.
    Tick(Timestamp),
    /// The server took it.
    Sent,
    /// Its server lists the copy it keeps of it in Sent: it went, whatever was said to its tries, or
    /// never was.
    Found,
    /// The person says it arrived after all, in a try whose answer never came.
    Arrived,
    /// The try failed at this time.
    Failed(Failure, Timestamp),
    /// The person took it back while it was held or scheduled: Undo.
    TakeBack,
    /// The person asked for it to go now: Send Again, Try Now, or Send Now for one scheduled.
    SendNow,
    /// The way to the server is open again at this time: a message waiting out the time after a
    /// failed try is tried at once, rather than up to an hour later.
    Hurry(Timestamp),
    /// Ore is closing: no one is left to take back what is held, so it goes now rather than wait
    /// for Ore to open again. What is scheduled keeps its time.
    Closing,
    /// The person took it out of the outbox, to change it or to throw it away: one whose tries
    /// failed, or one scheduled.
    Withdraw,
}

/// What a step asks of whoever keeps the outbox.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Nothing: the event means nothing in the phase it came in.
    None,
    /// Its phase changed; keep it as it now is.
    Changed,
    /// Hand it to its account's server.
    Send,
    /// It went: file the copy Sent keeps, and let it go.
    Delivered,
    /// Out of the outbox: let it go, handing its draft back.
    Removed,
}

/// Moves a message in `phase` on by `event`.
pub fn step(phase: &mut Phase, event: Event) -> Effect {
    let next = match (&*phase, event) {
        (Phase::Held { until: at } | Phase::Scheduled { at }, Event::Tick(now)) if *at <= now => FIRST_TRY,
        (Phase::Scheduled { .. }, Event::SendNow) => FIRST_TRY,
        (Phase::Held { .. }, Event::Closing) => FIRST_TRY,
        (&Phase::Retrying { at, tries, maybe_sent, .. }, Event::Tick(now)) if at <= now => {
            Phase::Sending { tries: tries + 1, maybe_sent }
        }
        (Phase::Retrying { at, tries, error, maybe_sent }, Event::Hurry(now)) if *at > now => {
            Phase::Retrying { at: now, tries: *tries, error: error.clone(), maybe_sent: *maybe_sent }
        }
        (&(Phase::Retrying { tries, maybe_sent, .. } | Phase::Unsent { tries, maybe_sent, .. }), Event::SendNow) => {
            Phase::Sending { tries: tries + 1, maybe_sent }
        }
        (&Phase::Sending { tries, maybe_sent }, Event::Failed(failure, now)) => match failure {
            Failure::Later(error) => Phase::Retrying { at: now + wait_after(tries), tries, error, maybe_sent },
            Failure::Refused(error) => Phase::Unsent { tries, error, maybe_sent },
            Failure::Uncertain(error) => Phase::Unsent { tries, error, maybe_sent: true },
        },
        (Phase::Sending { .. }, Event::Sent)
        | (Phase::Sending { .. } | Phase::Retrying { .. } | Phase::Unsent { .. }, Event::Found)
        | (Phase::Retrying { maybe_sent: true, .. } | Phase::Unsent { maybe_sent: true, .. }, Event::Arrived) => {
            return Effect::Delivered;
        }
        (Phase::Held { .. } | Phase::Scheduled { .. }, Event::TakeBack)
        | (Phase::Scheduled { .. } | Phase::Retrying { .. } | Phase::Unsent { .. }, Event::Withdraw) => {
            return Effect::Removed;
        }
        _ => return Effect::None,
    };
    let effect = if matches!(next, Phase::Sending { .. }) { Effect::Send } else { Effect::Changed };
    *phase = next;
    effect
}

#[cfg(test)]
mod tests;
