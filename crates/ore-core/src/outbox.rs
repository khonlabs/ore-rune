//! Mail on its way out. A message sent is held a moment, for the person to take it back, then goes
//! to its account's server; one scheduled waits for the time the person chose, kept while Ore is
//! closed and sent once it opens if that time passed meanwhile. A try that fails for a reason that
//! passes (no connection, a server busy or down) is made again, later each time, or as soon as the
//! way to the server opens again; a message refused for good waits for the person to send it again,
//! change it or throw it away.
//!
//! Outlook sends the drafts it keeps, by name ([`Provider::sends_drafts`](crate::Provider::sends_drafts)):
//! a message goes there in two steps. It is put together as a draft first, which sends nothing
//! however it ends ([`Phase::Preparing`]); then that draft is sent, by the name Ore keeps for it
//! before it asks ([`Phase::Sending`]). Any other server is handed the message whole, with nothing
//! to prepare.
//!
//! A message lost on its way, with no word of whether its server took it, may have gone. Where it
//! has a name there, the server is asked what became of it ([`Phase::Settling`]), until it says that
//! the message went, or that it is a draft yet, to be sent again by the same name: so it goes once.
//! Only what no one can tell waits for the person, as every such message does where the server gave
//! none a name. Word may come yet: once its server lists the copy it keeps in Sent, the message went.
//!
//! What each message goes through is one state machine, [`step`]: the store keeps each message
//! with its [`Phase`], and the app does what each step returns.
//!
//! What is still to be asked of a message's server once it has left the outbox is asked as each
//! request to a server is ([`Stage`]). A message that went from an account whose server keeps no copy
//! of what it sends (SMTP) leaves a [`SentCopy`]: Ore files its copy in the server's Sent, a moment
//! later ([`COPY_WAIT`]), until the server has it or never will. One withdrawn, or found to have gone another way, may leave a draft
//! among those its server keeps, a [`Leftover`]: Ore takes it away, so that it isn't sent from
//! another device.

use jiff::{SignedDuration, Timestamp};

use crate::request;
use crate::retry::wait_after;
use crate::{Account, AccountId, Draft, MessageId, OutboxId, RemoteRef, Stage, Stamp};

/// What an interrupted try is said to have run into, when Ore opens again.
const CLOSED_WHILE_SENDING: &str = "Ore closed before the server answered.";

/// What a message that was being put together is said to have run into, when Ore opens again.
const CLOSED_WHILE_PREPARING: &str = "Ore closed before the message was ready to go.";

/// When what waited for Ore to open again is due: at once.
const AT_ONCE: Timestamp = Timestamp::UNIX_EPOCH;

/// A message just started on its way.
const FIRST_TRY: Phase = Phase::Preparing { tries: 1, maybe_sent: false, left: Left::Nothing };

/// How long after a try whose answer never came its server is first asked what became of the
/// message: most have gone by then. Each time it doesn't tell, the wait is three times as long.
const FIRST_LOOK: SignedDuration = SignedDuration::from_secs(5);

/// The longest a message waits between looks.
const LONGEST_LOOK: SignedDuration = SignedDuration::from_hours(1);

/// How many looks a message is a draft yet at before it is taken not to have gone: a minute's
/// worth, as its server may be at it still, and not say so.
const LOOKS_AT_A_DRAFT: u32 = 3;

/// How many looks find a message nowhere before no more is asked: ten minutes' worth, as a server may
/// not show what it just sent.
const LOOKS_FOR_NOTHING: u32 = 5;

/// How many looks find its server at sending a message before that is taken for stuck, for the
/// person to deal with: a day's worth.
const LOOKS_AT_ONE_GOING: u32 = 29;

/// How many looks in a row a server gives no answer to, unreachable or its account signed out, before the
/// message is given back to the person: a day's worth. Nothing of it can be changed or saved until then.
const LOOKS_UNANSWERED: u32 = 32;

/// How long Ore leaves a server that took a message before it files the copy in Sent: some file one
/// themselves a moment later, as Zoho's and Exchange's do, which is found there by then.
pub const COPY_WAIT: SignedDuration = SignedDuration::from_secs(10);

/// How long to wait before the next look for a message, after `looks` that didn't tell.
fn look_after(looks: u32) -> SignedDuration {
    (FIRST_LOOK * 3_i32.pow(looks.min(6))).min(LONGEST_LOOK)
}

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

/// What there may be of a message among the drafts on its server, where that sends the drafts it keeps.
/// None of it has been sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Left {
    /// Nothing.
    Nothing,
    /// A draft may have been made whose name never came: only its Message-ID tells it.
    Unnamed,
    /// A draft by this name that is not to be sent, as it lacks some of the message's files or its
    /// server wouldn't send it: it is taken away before another is made.
    Spoiled(RemoteRef),
    /// The whole message, to be sent by this name.
    Ready(RemoteRef),
}

impl Left {
    /// The draft's name, where Ore knows it.
    pub fn name(&self) -> Option<&RemoteRef> {
        match self {
            Self::Nothing | Self::Unnamed => None,
            Self::Spoiled(name) | Self::Ready(name) => Some(name),
        }
    }

    /// This, once a try to make another draft may have come to something without Ore hearing.
    pub fn unheard(self) -> Self {
        match self {
            Self::Nothing => Self::Unnamed,
            left => left,
        }
    }
}

/// What a message that is no longer in the outbox may have left among the drafts on its server, which
/// Ore is to take away.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Leftover {
    /// The id the message had in the outbox.
    pub id: OutboxId,
    pub account: AccountId,
    /// The Message-ID the message was put together with.
    pub message_id: String,
    pub left: Left,
    /// Where taking it away stands.
    pub stage: Stage,
}

/// Where a message in the outbox stands. In each, `tries` counts the tries so far, the one under way
/// among them, and `maybe_sent` says that the server's answer to an earlier one never came and
/// nothing told since what became of it: the message may have arrived then, whatever is said to the
/// tries after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Held until `until`, for the person to take it back.
    Held { until: Timestamp },
    /// Waiting for `at`, the time the person chose for it to go.
    Scheduled { at: Timestamp },
    /// Being put together on its server as a draft, once what an earlier try left there, `left`, is
    /// taken away. It hasn't gone, however this ends.
    Preparing { tries: u32, maybe_sent: bool, left: Left },
    /// On its way: its server was asked to send `draft`, the message as it keeps it, or, where it
    /// keeps none, handed the message whole.
    Sending { tries: u32, maybe_sent: bool, draft: Option<RemoteRef> },
    /// The answer to a try never came, but `error`: its server is asked what became of `draft`, as
    /// `stage` says, `looks` answers so far not having told.
    Settling { tries: u32, maybe_sent: bool, draft: RemoteRef, error: String, looks: u32, stage: Stage },
    /// Waiting to be tried again at `at`, the last try having failed for a reason that passes,
    /// `error`.
    Retrying { at: Timestamp, tries: u32, error: String, maybe_sent: bool, left: Left },
    /// Not sent, and not tried again until the person asks, the last try having failed for `error`.
    /// When `maybe_sent`, it may have arrived; otherwise it certainly didn't.
    Unsent { tries: u32, error: String, maybe_sent: bool, left: Left },
}

impl Phase {
    /// When it moves on by the clock: the end of its hold, its next try, or the next look for it.
    pub fn due(&self) -> Option<Timestamp> {
        match self {
            Self::Held { until } => Some(*until),
            Self::Scheduled { at } | Self::Retrying { at, .. } => Some(*at),
            Self::Settling { stage, .. } => stage.due(),
            Self::Preparing { .. } | Self::Sending { .. } | Self::Unsent { .. } => None,
        }
    }

    /// Whether a try failed: it is late, and the person may want to know why.
    pub fn has_failed(&self) -> bool {
        match self {
            Self::Held { .. } | Self::Scheduled { .. } => false,
            Self::Preparing { tries, .. } | Self::Sending { tries, .. } => *tries > 1,
            Self::Settling { .. } | Self::Retrying { .. } | Self::Unsent { .. } => true,
        }
    }

    /// Whether it may have arrived already: a try of it was never answered.
    pub fn maybe_sent(&self) -> bool {
        match self {
            Self::Held { .. } | Self::Scheduled { .. } => false,
            Self::Settling { .. } => true,
            Self::Preparing { maybe_sent, .. }
            | Self::Sending { maybe_sent, .. }
            | Self::Retrying { maybe_sent, .. }
            | Self::Unsent { maybe_sent, .. } => *maybe_sent,
        }
    }

    /// Whether the person can have it go now, or take it out of the outbox to change it or throw
    /// it away: its tries failed, or it is scheduled, and it isn't on its way, nor perhaps gone while
    /// Ore finds that out, as they ask.
    pub fn takes_requests(&self) -> bool {
        matches!(self, Self::Scheduled { .. } | Self::Retrying { .. } | Self::Unsent { .. })
    }

    /// Whether the person can still take it back, as Undo does: held, or scheduled.
    pub fn can_take_back(&self) -> bool {
        matches!(self, Self::Held { .. } | Self::Scheduled { .. })
    }

    /// Whether it is on its way at this moment: its server is being asked to put it together or to
    /// send it.
    pub fn is_under_way(&self) -> bool {
        matches!(self, Self::Preparing { .. } | Self::Sending { .. })
    }

    /// The name of what its server has of it, where that sends the drafts it keeps and Ore knows it.
    pub fn draft(&self) -> Option<&RemoteRef> {
        match self {
            Self::Held { .. } | Self::Scheduled { .. } => None,
            Self::Sending { draft, .. } => draft.as_ref(),
            Self::Settling { draft, .. } => Some(draft),
            Self::Preparing { left, .. } | Self::Retrying { left, .. } | Self::Unsent { left, .. } => left.name(),
        }
    }

    /// What it leaves among the drafts on its server as it leaves the outbox from this phase other
    /// than by being sent: withdrawn, or found to have gone another way.
    pub fn leaves(self) -> Left {
        match self {
            Self::Held { .. } | Self::Scheduled { .. } | Self::Sending { .. } | Self::Settling { .. } => Left::Nothing,
            // One may be made of it yet.
            Self::Preparing { left, .. } => left.unheard(),
            Self::Retrying { left, .. } | Self::Unsent { left, .. } => left,
        }
    }

    /// The phase a message saved in this one is in when Ore opens again. One that was being put
    /// together goes on: it hadn't gone. One that was on its way when Ore closed may have reached the
    /// server, which is asked what became of it; where it has no name there, it waits for the person,
    /// who may not want it to arrive twice.
    pub fn reopened(self) -> Self {
        match self {
            Self::Preparing { tries, maybe_sent, left } => {
                let (error, left) = (CLOSED_WHILE_PREPARING.to_owned(), left.unheard());
                Self::Retrying { at: AT_ONCE, tries, error, maybe_sent, left }
            }
            Self::Sending { tries, maybe_sent, draft: Some(draft) } => {
                let (error, stage) = (CLOSED_WHILE_SENDING.to_owned(), Stage::first(AT_ONCE));
                Self::Settling { tries, maybe_sent, draft, error, looks: 0, stage }
            }
            Self::Sending { tries, draft: None, .. } => {
                Self::Unsent { tries, error: CLOSED_WHILE_SENDING.to_owned(), maybe_sent: true, left: Left::Nothing }
            }
            Self::Settling { tries, maybe_sent, draft, error, looks, stage } => {
                Self::Settling { tries, maybe_sent, draft, error, looks, stage: stage.reopened() }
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
    /// Lost on its way, the server's answer never coming: it may have arrived, unless it was only
    /// being put together.
    Uncertain(String),
}

/// A try that failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failed {
    pub why: Failure,
    /// What it left among the drafts on its server; none for what was there as it started.
    pub left: Option<Left>,
}

impl From<Failure> for Failed {
    fn from(why: Failure) -> Self {
        Self { why, left: None }
    }
}

/// What a look for a message on its server found, after a try to send it was never answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// A draft, which nothing is sending.
    Draft,
    /// Its server is sending it.
    Going,
    /// Nothing, by its name or by its Message-ID in Sent.
    Nothing,
    /// The server couldn't be asked.
    Unanswered,
}

/// What happens to a message in the outbox.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The clock reached this time.
    Tick(Timestamp),
    /// Its server has it ready to be sent, as the draft by this name; none where it is handed over
    /// whole.
    Prepared(Option<RemoteRef>),
    /// The server took it, as it says itself, or as is found there.
    Sent,
    /// Its server lists the copy it keeps of it in Sent: it went, whatever was said to its tries, or
    /// never was.
    Found,
    /// The person says it arrived after all, in a try whose answer never came.
    Arrived,
    /// The try failed at this time.
    Failed(Failed, Timestamp),
    /// Its server was asked at this time what became of it, and it isn't known to have gone.
    Looked(Look, Timestamp),
    /// The person took it back while it was held or scheduled: Undo.
    TakeBack,
    /// The person asked for it to go now: Send Again, Try Now, or Send Now for one scheduled.
    SendNow,
    /// The way to the server is open again at this time: a message waiting out the time after a
    /// failed try, or a look that couldn't be made, is tried or looked for at once, rather than up to
    /// an hour later.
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
    /// Hand it to its account's server, for what its phase says: to be put together there, sent, or
    /// looked for.
    HandOver,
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
        (Phase::Preparing { tries, maybe_sent, .. }, Event::Prepared(draft)) => {
            Phase::Sending { tries: *tries, maybe_sent: *maybe_sent, draft }
        }
        (Phase::Preparing { tries, maybe_sent, left }, Event::Failed(failed, now)) => {
            let left = failed.left.unwrap_or_else(|| left.clone());
            unprepared(*tries, *maybe_sent, left, failed.why, now)
        }
        (Phase::Sending { tries, maybe_sent, draft }, Event::Failed(failed, now)) => {
            undelivered(*tries, *maybe_sent, draft.clone(), failed, now)
        }
        (Phase::Settling { .. }, event @ (Event::Tick(_) | Event::Hurry(_) | Event::Looked(..))) => {
            return settle(phase, event);
        }
        (Phase::Retrying { at, tries, maybe_sent, left, .. }, Event::Tick(now)) if *at <= now => {
            try_again(*tries, *maybe_sent, left.clone())
        }
        (Phase::Retrying { tries, maybe_sent, left, .. }, Event::SendNow) => {
            try_again(*tries, *maybe_sent, left.clone())
        }
        (Phase::Retrying { at, tries, error, maybe_sent, left }, Event::Hurry(now)) if *at > now => Phase::Retrying {
            at: now,
            tries: *tries,
            error: error.clone(),
            maybe_sent: *maybe_sent,
            left: left.clone(),
        },
        // What was refused, or found nowhere, is made anew.
        (Phase::Unsent { tries, maybe_sent, left, .. }, Event::SendNow) => {
            Phase::Preparing { tries: tries + 1, maybe_sent: *maybe_sent, left: left.clone() }
        }
        (Phase::Preparing { .. } | Phase::Sending { .. } | Phase::Settling { .. }, Event::Sent)
        | (
            Phase::Preparing { .. }
            | Phase::Sending { .. }
            | Phase::Settling { .. }
            | Phase::Retrying { .. }
            | Phase::Unsent { .. },
            Event::Found,
        )
        | (Phase::Retrying { maybe_sent: true, .. } | Phase::Unsent { maybe_sent: true, .. }, Event::Arrived) => {
            return Effect::Delivered;
        }
        (Phase::Held { .. } | Phase::Scheduled { .. }, Event::TakeBack)
        | (Phase::Scheduled { .. } | Phase::Retrying { .. } | Phase::Unsent { .. }, Event::Withdraw) => {
            return Effect::Removed;
        }
        _ => return Effect::None,
    };
    let effect = if next.is_under_way() { Effect::HandOver } else { Effect::Changed };
    *phase = next;
    effect
}

/// The try after `tries`, of a message of which `left` is on its server: sent from there when it is
/// ready to be.
fn try_again(tries: u32, maybe_sent: bool, left: Left) -> Phase {
    let tries = tries + 1;
    match left {
        Left::Ready(draft) => Phase::Sending { tries, maybe_sent, draft: Some(draft) },
        left => Phase::Preparing { tries, maybe_sent, left },
    }
}

/// Where a message stands whose `tries`th try to put it together on its server failed at `now`, for
/// `why`, leaving `left` there. It hasn't gone: one no answer came to is made again too.
fn unprepared(tries: u32, maybe_sent: bool, left: Left, why: Failure, now: Timestamp) -> Phase {
    match why {
        Failure::Later(error) | Failure::Uncertain(error) => {
            Phase::Retrying { at: now + wait_after(tries), tries, error, maybe_sent, left }
        }
        Failure::Refused(error) => Phase::Unsent { tries, error, maybe_sent, left },
    }
}

/// Where a message stands whose `tries`th try to send it, as `draft` where its server keeps it,
/// `failed` at `now`. One its server refused is not sent by that name again.
fn undelivered(tries: u32, maybe_sent: bool, draft: Option<RemoteRef>, failed: Failed, now: Timestamp) -> Phase {
    let left = |kept: fn(RemoteRef) -> Left, draft: Option<RemoteRef>| {
        failed.left.or_else(|| draft.map(kept)).unwrap_or(Left::Nothing)
    };
    match (failed.why, draft) {
        (Failure::Later(error), draft) => {
            let at = now + wait_after(tries);
            Phase::Retrying { at, tries, error, maybe_sent, left: left(Left::Ready, draft) }
        }
        (Failure::Refused(error), draft) => {
            Phase::Unsent { tries, error, maybe_sent, left: left(Left::Spoiled, draft) }
        }
        (Failure::Uncertain(error), Some(draft)) => {
            let stage = Stage::first(now + look_after(0));
            Phase::Settling { tries, maybe_sent, draft, error, looks: 0, stage }
        }
        (Failure::Uncertain(error), None) => Phase::Unsent { tries, error, maybe_sent: true, left: Left::Nothing },
    }
}

/// Moves a message being settled on by `event`: it is looked for as its stage says, until a look
/// tells, or enough of them didn't.
fn settle(phase: &mut Phase, event: Event) -> Effect {
    let Phase::Settling { tries, maybe_sent, draft, error, looks, stage } = phase else { return Effect::None };
    let (tries, maybe_sent) = (*tries, *maybe_sent);
    let asking = match event {
        Event::Tick(now) => request::step(stage, request::Event::Tick(now)),
        // One not looked for yet, or whose last look was answered, waits for its server's sake.
        Event::Hurry(now) if stage.tries() > 0 => request::step(stage, request::Event::Hurry(now)),
        Event::Looked(Look::Unanswered, _)
            if matches!(stage, Stage::Asked { .. }) && stage.tries() >= LOOKS_UNANSWERED =>
        {
            let (error, left) = (std::mem::take(error), Left::Spoiled(draft.clone()));
            *phase = Phase::Unsent { tries, error, maybe_sent: true, left };
            return Effect::Changed;
        }
        Event::Looked(Look::Unanswered, now) => request::step(stage, request::Event::Later(now)),
        Event::Looked(look, now) if matches!(stage, Stage::Asked { .. }) => {
            *looks += 1;
            let enough = match look {
                Look::Draft => LOOKS_AT_A_DRAFT,
                Look::Going => LOOKS_AT_ONE_GOING,
                Look::Nothing | Look::Unanswered => LOOKS_FOR_NOTHING,
            };
            if *looks < enough {
                *stage = Stage::first(now + look_after(*looks));
            } else {
                let (error, draft) = (std::mem::take(error), draft.clone());
                *phase = if look == Look::Draft {
                    // It didn't go.
                    let left = Left::Ready(draft);
                    Phase::Retrying { at: now + wait_after(tries), tries, error, maybe_sent, left }
                } else {
                    Phase::Unsent { tries, error, maybe_sent: true, left: Left::Spoiled(draft) }
                };
            }
            return Effect::Changed;
        }
        _ => return Effect::None,
    };
    match asking {
        request::Effect::None => Effect::None,
        request::Effect::Changed => Effect::Changed,
        request::Effect::Ask => Effect::HandOver,
    }
}

#[cfg(test)]
mod tests;
