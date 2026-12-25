//! Mail on its way out. A message sent is held a moment, for the person to take it back, then goes
//! to its account's server; one scheduled waits for the time the person chose, kept while Ore is
//! closed and sent once it opens if that time passed meanwhile. A try that fails for a reason that
//! passes (no connection, a server busy or down) is made again, later each time, or as soon as the
//! way to the server opens again; a message refused for good waits for the person to send it again,
//! change it or throw it away.
//!
//! How a message goes, and what can be learnt of it after, is its server's to say ([`Delivery`]). Gmail
//! and Outlook name a message before they send it, so it goes there in two steps. The server has it
//! ready first, which sends nothing however it ends ([`Phase::Preparing`]); then it is sent, by the name
//! Ore keeps for it before it asks ([`Phase::Sending`]). Any other server is handed the message whole,
//! with nothing to prepare.
//!
//! A message lost on its way, with no word of whether its server took it, may have gone. The server is
//! asked what became of it ([`Phase::Settling`]): by its name, where it has one, until the server says
//! that it went, or that it hasn't, and is to be sent by the same name again; else in Sent, where the
//! server keeps a copy of what it sends. So it goes once. Only what no one can tell waits for the
//! person. Word may come yet: once its server lists the copy it keeps in Sent, the message went.
//!
//! What each message goes through is one state machine, [`step`]: the store keeps each message
//! with its [`Phase`], and the app does what each step returns.
//!
//! What is still to be asked of a message's server once it has left the outbox is asked as each
//! request to a server is ([`Stage`]). A message that went from an account whose server keeps no copy
//! of what it sends (SMTP) leaves a [`SentCopy`]: Ore files its copy in the server's Sent, a moment
//! later ([`COPY_WAIT`]), until the server has it or never will. One withdrawn, or found to have gone
//! another way, may leave a draft among those its server keeps, a [`Leftover`]: Ore takes it away, so
//! that it isn't sent from another device.

use jiff::{SignedDuration, Timestamp};

use crate::request;
use crate::retry::{LONGEST_WAIT, wait_after};
use crate::{Account, AccountId, Delivery, Draft, MessageId, OutboxId, RemoteRef, Stage, Stamp};

/// What an interrupted try is said to have run into, when Ore opens again.
const CLOSED_WHILE_SENDING: &str = "Ore closed before the server answered.";

/// What a message that was being put together is said to have run into, when Ore opens again.
const CLOSED_WHILE_PREPARING: &str = "Ore closed before the message was ready to go.";

/// When what waited for Ore to open again is due: at once.
const AT_ONCE: Timestamp = Timestamp::UNIX_EPOCH;

/// The longest a message sent is held for the person to take it back. One held longer than this from now
/// is by a clock set back since.
pub const LONGEST_HOLD: SignedDuration = SignedDuration::from_secs(60);

/// How long after a try whose answer never came its server is first asked what became of the
/// message: most have gone by then. Each time it doesn't tell, the wait is three times as long.
const FIRST_LOOK: SignedDuration = SignedDuration::from_secs(5);

/// The longest a message waits between looks.
const LONGEST_LOOK: SignedDuration = SignedDuration::from_hours(1);

/// How many looks find a message a draft yet before it is taken not to have gone: a minute's worth, as
/// its server may be at it still, and not say so.
const LOOKS_AT_A_DRAFT: u32 = 3;

/// How many looks find a message nowhere before no more is asked: ten minutes' worth, as a server may
/// not show what it just sent.
const LOOKS_FOR_NOTHING: u32 = 5;

/// How many looks find its server at sending a message before that is taken for stuck, for the
/// person to deal with: a day's worth.
const LOOKS_AT_ONE_GOING: u32 = 29;

/// How many looks in a row a server out of reach gives no answer to before the message is given back to the
/// person: a day's worth. Nothing of it can be changed or saved until then.
const LOOKS_UNANSWERED: u32 = 32;

/// How many times in a row, and for how long at least, a server asked whether an earlier try went can't say
/// before that is left to the person. Other mail going has it asked sooner, and doesn't use up the time.
const TIMES_UNTOLD: u32 = 8;
const UNTOLD_FOR: SignedDuration = SignedDuration::from_mins(30);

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
    /// When it was sent, and what its Message-ID is made from, the same for every try.
    pub stamp: Stamp,
    /// When the person gave it to Ore to send, whatever it is dated: no try of it was made before.
    pub given: Timestamp,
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

/// A message that went, for the person to be told so and shown its copy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Went {
    /// The id it had in the outbox.
    pub id: OutboxId,
    pub account: AccountId,
    pub subject: String,
    /// The Message-ID it was handed over with.
    pub message_id: String,
}

/// A message that went, whose copy Ore is to file in its account's Sent on the server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SentCopy {
    /// The id it had in the outbox.
    pub id: OutboxId,
    /// The message as the person wrote it, and what it went with: the copy is built from them again.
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

/// What there may be of a message on its server before it goes, where the server names it first
/// ([`Delivery::Named`]). None of it has been sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Left {
    /// Nothing.
    Nothing,
    /// Something may be there whose name never came: only its Message-ID tells it.
    Unnamed,
    /// What has this name is not to be sent, as it lacks some of the message, its server wouldn't send
    /// it, or it may be sent already: it is dealt with before the message is made ready anew.
    Spoiled(RemoteRef),
    /// The message, to be sent by this name.
    Ready(RemoteRef),
}

impl Left {
    /// Its name, where Ore knows it.
    pub fn name(&self) -> Option<&RemoteRef> {
        match self {
            Self::Nothing | Self::Unnamed => None,
            Self::Spoiled(name) | Self::Ready(name) => Some(name),
        }
    }

    /// Its name, taken, where Ore knows it.
    pub fn into_name(self) -> Option<RemoteRef> {
        match self {
            Self::Nothing | Self::Unnamed => None,
            Self::Spoiled(name) | Self::Ready(name) => Some(name),
        }
    }

    /// This, once a try to make the message ready may have come to something without Ore hearing.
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

/// Whether the tries before may have sent a message, as it is made ready to go again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Earlier {
    /// None did, as far as anyone told.
    Unsent,
    /// One may have: its server, asked, can't say yet.
    Untold(Untold),
    /// One may have, and the person had it go all the same.
    Risked,
}

/// The answers of a server that can't say whether a try went: how many so far, none having told, and when
/// the first came.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Untold {
    pub times: u32,
    pub since: Timestamp,
}

impl Untold {
    /// Whether to ask no more, at `now`.
    fn is_enough(self, now: Timestamp) -> bool {
        self.times >= TIMES_UNTOLD && now.duration_since(self.since) >= UNTOLD_FOR
    }
}

impl Earlier {
    /// Whether one may have, where the person had it go again only `if maybe_sent` knowing so.
    fn risked(maybe_sent: bool) -> Self {
        if maybe_sent { Self::Risked } else { Self::Unsent }
    }

    /// Whether one may have.
    pub fn maybe_sent(self) -> bool {
        self != Self::Unsent
    }

    /// This, its server having said at `now` that it can't tell.
    fn untold(self, now: Timestamp) -> Self {
        match self {
            Self::Unsent => Self::Untold(Untold { times: 1, since: now }),
            // The clock may have been set back since.
            Self::Untold(Untold { times, since }) => Self::Untold(Untold { times: times + 1, since: since.min(now) }),
            Self::Risked => Self::Risked,
        }
    }
}

/// Where a message in the outbox stands. In each, `tries` counts the tries so far, the one under way
/// among them. `earlier` says whether those may have sent it, as it is made ready to go again; once it is on
/// its way, `maybe_sent` says that one may have, and that the person had it go all the same.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Held until `until`, for the person to take it back.
    Held { until: Timestamp },
    /// Waiting for `at`, the time the person chose for it to go.
    Scheduled { at: Timestamp },
    /// Being made ready on its server, once what an earlier try left there, `left`, is dealt with. It
    /// hasn't gone, however this ends.
    Preparing { tries: u32, earlier: Earlier, left: Left },
    /// On its way: its server was asked to send what it calls `name`, or, where it is handed messages
    /// whole, was handed this one.
    Sending { tries: u32, maybe_sent: bool, name: Option<RemoteRef> },
    /// The answer to a try never came, but `error`: its server is asked what became of the message, by
    /// the `name` it had there or in Sent, as `stage` says, its last `looks`, if any, not having told.
    Settling {
        tries: u32,
        maybe_sent: bool,
        name: Option<RemoteRef>,
        error: String,
        looks: Option<Looks>,
        stage: Stage,
    },
    /// Waiting to be tried again at `at`, the last try having failed for a reason that passes,
    /// `error`.
    Retrying { at: Timestamp, tries: u32, error: String, earlier: Earlier, left: Left },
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

    /// The time the person chose for it to go, while it waits for that.
    pub fn scheduled_for(&self) -> Option<Timestamp> {
        match self {
            Self::Scheduled { at } => Some(*at),
            _ => None,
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
            Self::Preparing { earlier, .. } | Self::Retrying { earlier, .. } => earlier.maybe_sent(),
            Self::Sending { maybe_sent, .. } | Self::Unsent { maybe_sent, .. } => *maybe_sent,
        }
    }

    /// Whether Ore is finding out from its server if a try sent it, and has it go again only if none did.
    pub fn is_unsettled(&self) -> bool {
        match self {
            Self::Settling { .. } => true,
            Self::Preparing { earlier, .. } | Self::Retrying { earlier, .. } => matches!(earlier, Earlier::Untold(_)),
            Self::Held { .. } | Self::Scheduled { .. } | Self::Sending { .. } | Self::Unsent { .. } => false,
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

    /// Whether it is on its way at this moment: its server is being asked to have it ready or to send it.
    pub fn is_under_way(&self) -> bool {
        matches!(self, Self::Preparing { .. } | Self::Sending { .. })
    }

    /// What its server calls what it has of it, where it names messages first and Ore knows it.
    pub fn name(&self) -> Option<&RemoteRef> {
        match self {
            Self::Held { .. } | Self::Scheduled { .. } => None,
            Self::Sending { name, .. } | Self::Settling { name, .. } => name.as_ref(),
            Self::Preparing { left, .. } | Self::Retrying { left, .. } | Self::Unsent { left, .. } => left.name(),
        }
    }

    /// What it leaves on its server as it leaves the outbox from this phase other than by its server
    /// answering that it sent it: withdrawn, or found to have gone, its copy being `gone_as`.
    pub fn leaves(self, gone_as: Option<&RemoteRef>) -> Left {
        let beside_it = |left: Left| if gone_as.is_some() && left.name() == gone_as { Left::Nothing } else { left };
        match self {
            Self::Held { .. } | Self::Scheduled { .. } => Left::Nothing,
            // One may be made of it yet.
            Self::Preparing { left, .. } => beside_it(left).unheard(),
            Self::Sending { name, .. } | Self::Settling { name, .. } => {
                beside_it(name.map_or(Left::Nothing, Left::Spoiled))
            }
            Self::Retrying { left, .. } | Self::Unsent { left, .. } => beside_it(left),
        }
    }

    /// The phase a message saved in this one is in when Ore opens again. One that was being made ready
    /// goes on: it hadn't gone. One that was on its way when Ore closed may have reached the server: it is
    /// as one whose answer never came ([`lost`]), looked for at once where it can be.
    pub fn reopened(self, delivery: Delivery) -> Self {
        match self {
            Self::Preparing { tries, earlier, left } => {
                let (error, left) = (CLOSED_WHILE_PREPARING.to_owned(), left.unheard());
                Self::Retrying { at: AT_ONCE, tries, error, earlier, left }
            }
            Self::Sending { tries, maybe_sent, name } => {
                lost(tries, maybe_sent, name, CLOSED_WHILE_SENDING.to_owned(), AT_ONCE, delivery)
            }
            Self::Settling { tries, maybe_sent, name, error, looks, stage } => {
                Self::Settling { tries, maybe_sent, name, error, looks, stage: stage.reopened() }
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
    /// Turned back as the server didn't let Ore in. Tried again once the person signs in again
    /// ([`Event::Hurry`]), and seldom until then, as the server may have it wrong: one asked over and over
    /// with what it turned down may lock the account.
    SignIn(String),
    /// Refused for good: a recipient the server won't take, a message too large. Sent again only
    /// when the person asks.
    Refused(String),
    /// Lost on its way, the server's answer never coming: it may have arrived, unless it was only
    /// being made ready.
    Uncertain(String),
    /// Not made ready, as the server was asked whether an earlier try went and can't say. Asked again, later
    /// each time, and left to the person when it can't for long ([`UNTOLD_FOR`]): only they have a message
    /// go in doubt.
    Untold(String),
}

impl Failure {
    /// How long to wait after `tries` tries, the last having failed so, before the next.
    fn wait(&self, tries: u32) -> SignedDuration {
        if matches!(self, Self::SignIn(_)) { LONGEST_WAIT } else { wait_after(tries) }
    }
}

/// A try that failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failed {
    pub why: Failure,
    /// What it left on its server; none for what was there as it started.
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
    /// The message by its name, which certainly hasn't gone.
    Unsent,
    /// What doesn't tell yet whether it went.
    Unclear(Unclear),
    /// The server couldn't be asked.
    Unanswered,
    /// The server didn't let Ore in: only the person's signing in again lets it be asked.
    Barred,
}

/// What a look finds of a message that may yet go, or have gone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unclear {
    /// A draft by its name, which nothing seems to be sending: its server may be about to.
    Draft,
    /// Its server is sending it.
    Going,
    /// Nothing, by its name or by its Message-ID in Sent.
    Nothing,
}

impl Unclear {
    /// How many looks in a row that find it are enough to go by.
    fn enough(self) -> u32 {
        match self {
            Self::Draft => LOOKS_AT_A_DRAFT,
            Self::Going => LOOKS_AT_ONE_GOING,
            Self::Nothing => LOOKS_FOR_NOTHING,
        }
    }
}

/// The last looks for a message: how many in a row found the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Looks {
    pub found: Unclear,
    pub times: u32,
}

impl Looks {
    /// These, and one more that `found` this.
    fn and(looks: Option<Self>, found: Unclear) -> Self {
        let before = looks.filter(|looks| looks.found == found).map_or(0, |looks| looks.times);
        Self { found, times: before + 1 }
    }

    fn are_enough(self) -> bool {
        self.times >= self.found.enough()
    }
}

/// What happens to a message in the outbox.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The clock reached this time.
    Tick(Timestamp),
    /// Its server has it ready to be sent, by this name.
    Prepared(RemoteRef),
    /// The server took it, as it says itself, or as is found there.
    Sent,
    /// Its server lists the copy it keeps of it, by this name: it went, whatever was said to its tries, or
    /// never was.
    Found(RemoteRef),
    /// The person says it arrived after all, in a try whose answer never came.
    Arrived,
    /// The try failed at this time.
    Failed(Failed, Timestamp),
    /// Its server was asked at this time what became of it, and it isn't known to have gone.
    Looked(Look, Timestamp),
    /// The person took it back while it was held or scheduled: Undo.
    TakeBack,
    /// The person asked at this time for it to go now: Send Again, Try Now, or Send Now for one
    /// scheduled. It is due, and goes once its account's mail before it has. One that may have gone they were
    /// told of, and have it go all the same.
    SendNow(Timestamp),
    /// The way to the server is open again at this time: a message waiting out the time after a
    /// failed try, or a look that couldn't be made, is tried or looked for at once, rather than up to
    /// an hour later.
    Hurry(Timestamp),
    /// The server turned another of the account's messages back at this time as it didn't let Ore in, for
    /// this reason: one that is due, or waits for a later try, waits for the person to sign in again too,
    /// and isn't turned back in its turn.
    Barred(String, Timestamp),
    /// Ore is closing at this time: no one is left to take back what is held, so it is due now rather
    /// than wait for Ore to open again. What is scheduled keeps its time.
    Closing(Timestamp),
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
    /// Hand it to its account's server, for what its phase says: to be made ready there, sent, or
    /// looked for.
    HandOver,
    /// It went: file the copy Sent keeps, and let it go.
    Delivered,
    /// Out of the outbox: let it go, handing its draft back.
    Removed,
}

/// Moves a message in `phase`, whose server takes mail by `delivery`, on by `event`.
pub fn step(phase: &mut Phase, event: Event, delivery: Delivery) -> Effect {
    let next = match (&*phase, event) {
        (Phase::Held { until: at } | Phase::Scheduled { at }, Event::Tick(now)) if *at <= now => {
            next_try(0, Earlier::Unsent, Left::Nothing, delivery)
        }
        (Phase::Held { until }, Event::Tick(now)) if *until > now + LONGEST_HOLD => {
            Phase::Held { until: now + LONGEST_HOLD }
        }
        (Phase::Held { until }, Event::Closing(now)) if *until > now => Phase::Held { until: now },
        (Phase::Scheduled { at }, Event::SendNow(now)) if *at > now => Phase::Scheduled { at: now },
        (Phase::Preparing { tries, earlier, .. }, Event::Prepared(name)) => sending(*tries, *earlier, Some(name)),
        (Phase::Preparing { tries, earlier, left }, Event::Failed(failed, now)) => {
            let left = failed.left.unwrap_or_else(|| left.clone());
            unprepared(*tries, *earlier, left, failed.why, now)
        }
        (Phase::Sending { tries, maybe_sent, name }, Event::Failed(failed, now)) => {
            undelivered(*tries, *maybe_sent, name.clone(), failed, now, delivery)
        }
        (Phase::Settling { .. }, event @ (Event::Tick(_) | Event::Hurry(_) | Event::Looked(..))) => {
            return settle(phase, event);
        }
        (Phase::Retrying { at, tries, earlier, left, .. }, Event::Tick(now)) if *at <= now => {
            next_try(*tries, *earlier, left.clone(), delivery)
        }
        (Phase::Retrying { at, tries, error, earlier: Earlier::Untold(_), left }, Event::SendNow(now)) => {
            let (at, error, left) = (now.min(*at), error.clone(), left.clone());
            Phase::Retrying { at, tries: *tries, error, earlier: Earlier::Risked, left }
        }
        (Phase::Retrying { at, tries, error, earlier, left }, event) if let Some(at) = sooner(*at, *tries, &event) => {
            Phase::Retrying { at, tries: *tries, error: error.clone(), earlier: *earlier, left: left.clone() }
        }
        (Phase::Held { until: at } | Phase::Scheduled { at }, Event::Barred(error, now)) if *at <= now => {
            let (at, earlier) = (now + LONGEST_WAIT, Earlier::Unsent);
            Phase::Retrying { at, tries: 0, error, earlier, left: Left::Nothing }
        }
        (Phase::Retrying { tries, earlier, left, .. }, Event::Barred(error, now)) => {
            let at = now + LONGEST_WAIT;
            Phase::Retrying { at, tries: *tries, error, earlier: *earlier, left: left.clone() }
        }
        (Phase::Unsent { tries, error, maybe_sent, left }, Event::SendNow(now)) => {
            let (error, earlier, left) = (error.clone(), Earlier::risked(*maybe_sent), left.clone());
            Phase::Retrying { at: now, tries: *tries, error, earlier, left }
        }
        (Phase::Preparing { .. } | Phase::Sending { .. } | Phase::Settling { .. }, Event::Sent)
        | (
            Phase::Preparing { .. }
            | Phase::Sending { .. }
            | Phase::Settling { .. }
            | Phase::Retrying { .. }
            | Phase::Unsent { .. },
            Event::Found(_),
        )
        | (
            Phase::Retrying { earlier: Earlier::Untold(_) | Earlier::Risked, .. }
            | Phase::Unsent { maybe_sent: true, .. },
            Event::Arrived,
        ) => return Effect::Delivered,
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
/// ready to be, made ready first where it isn't, or handed over whole.
fn next_try(tries: u32, earlier: Earlier, left: Left, delivery: Delivery) -> Phase {
    let tries = tries + 1;
    match (delivery, left) {
        (Delivery::Kept | Delivery::Untold, _) => sending(tries, earlier, None),
        (Delivery::Named, Left::Ready(name)) => sending(tries, earlier, Some(name)),
        (Delivery::Named, left) => Phase::Preparing { tries, earlier, left },
    }
}

/// The `tries`th try, on its way by `name`. A server that couldn't say of the `earlier` ones has told by now
/// that none went.
fn sending(tries: u32, earlier: Earlier, name: Option<RemoteRef>) -> Phase {
    Phase::Sending { tries, maybe_sent: earlier == Earlier::Risked, name }
}

/// When a message to be tried again at `at`, after `tries` tries, is by `event`, where that is sooner:
/// as the person asks, once the way to its server is open, or, for one that would wait longer than any
/// does by a clock set back since, as long from now as after that many tries.
fn sooner(at: Timestamp, tries: u32, event: &Event) -> Option<Timestamp> {
    let due = match event {
        Event::SendNow(now) | Event::Hurry(now) => *now,
        Event::Tick(now) if at > *now + LONGEST_WAIT => *now + wait_after(tries),
        _ => return None,
    };
    (due < at).then_some(due)
}

/// Where a message stands whose `tries`th try to have it ready on its server failed at `now`, for
/// `why`, leaving `left` there. It hasn't gone: one no answer came to is made again too.
fn unprepared(tries: u32, earlier: Earlier, left: Left, why: Failure, now: Timestamp) -> Phase {
    let at = now + why.wait(tries);
    match why {
        Failure::Later(error) | Failure::SignIn(error) | Failure::Uncertain(error) => {
            Phase::Retrying { at, tries, error, earlier, left }
        }
        Failure::Refused(error) => Phase::Unsent { tries, error, maybe_sent: earlier.maybe_sent(), left },
        Failure::Untold(error) => match earlier.untold(now) {
            Earlier::Untold(untold) if untold.is_enough(now) => Phase::Unsent { tries, error, maybe_sent: true, left },
            // As often as it couldn't say, not as was tried: it was reached.
            earlier @ Earlier::Untold(untold) => {
                Phase::Retrying { at: now + wait_after(untold.times), tries, error, earlier, left }
            }
            earlier @ (Earlier::Unsent | Earlier::Risked) => Phase::Retrying { at, tries, error, earlier, left },
        },
    }
}

/// Where a message stands whose `tries`th try to send it, by `name` where its server gave it one,
/// `failed` at `now`. One its server refused is not sent by that name again.
fn undelivered(
    tries: u32,
    maybe_sent: bool,
    name: Option<RemoteRef>,
    failed: Failed,
    now: Timestamp,
    delivery: Delivery,
) -> Phase {
    let left = |kept: fn(RemoteRef) -> Left, name: Option<RemoteRef>| {
        failed.left.or_else(|| name.map(kept)).unwrap_or(Left::Nothing)
    };
    let at = now + failed.why.wait(tries);
    match failed.why {
        Failure::Later(error) | Failure::SignIn(error) | Failure::Untold(error) => {
            let earlier = Earlier::risked(maybe_sent);
            Phase::Retrying { at, tries, error, earlier, left: left(Left::Ready, name) }
        }
        Failure::Refused(error) => Phase::Unsent { tries, error, maybe_sent, left: left(Left::Spoiled, name) },
        Failure::Uncertain(error) => lost(tries, maybe_sent, name, error, now + look_after(0), delivery),
    }
}

/// Where a message stands whose `tries`th try to send it, by `name` where its server gave it one, was
/// never answered, but `error`: it is looked for from `at` on where its server can say, and waits for the
/// person where no one can tell.
fn lost(
    tries: u32,
    maybe_sent: bool,
    name: Option<RemoteRef>,
    error: String,
    at: Timestamp,
    delivery: Delivery,
) -> Phase {
    match delivery {
        Delivery::Named | Delivery::Kept => {
            Phase::Settling { tries, maybe_sent, name, error, looks: None, stage: Stage::first(at) }
        }
        Delivery::Untold => Phase::Unsent { tries, error, maybe_sent: true, left: Left::Nothing },
    }
}

/// Moves a message being settled on by `event`: it is looked for as its stage says, until a look
/// tells, or enough of them didn't.
fn settle(phase: &mut Phase, event: Event) -> Effect {
    let Phase::Settling { tries, maybe_sent, name, error, looks, stage } = phase else { return Effect::None };
    let asked = match (event, *stage) {
        // One not looked for yet, or whose last look was answered, waits for its server's sake.
        (Event::Hurry(_), stage) if stage.tries() == 0 => return Effect::None,
        (Event::Hurry(now), _) => request::Event::Hurry(now),
        (Event::Tick(now), _) => {
            *stage = stage.no_later_than(now + LONGEST_LOOK);
            request::Event::Tick(now)
        }
        (Event::Looked(Look::Unanswered, now), Stage::Asked { tries, .. }) if tries < LOOKS_UNANSWERED => {
            request::Event::Later(now)
        }
        (Event::Looked(Look::Barred, now), Stage::Asked { tries, .. }) => {
            // Not counted, as the person can have it asked: but for one, which has it hurried once they do.
            *stage = Stage::Due { at: now + LONGEST_WAIT, tries: tries.saturating_sub(1).max(1) };
            return Effect::Changed;
        }
        (Event::Looked(look, now), Stage::Asked { .. }) => {
            if let Look::Unclear(found) = look {
                let so_far = Looks::and(*looks, found);
                if !so_far.are_enough() {
                    (*looks, *stage) = (Some(so_far), Stage::first(now + look_after(so_far.times)));
                    return Effect::Changed;
                }
            }
            let (tries, error, name) = (*tries, std::mem::take(error), name.take());
            *phase = match (look, name) {
                (Look::Unsent | Look::Unclear(Unclear::Draft), Some(name)) => {
                    let (at, earlier) = (now + wait_after(tries), Earlier::risked(*maybe_sent));
                    Phase::Retrying { at, tries, error, earlier, left: Left::Ready(name) }
                }
                (_, name) => {
                    let left = name.map_or(Left::Nothing, Left::Spoiled);
                    Phase::Unsent { tries, error, maybe_sent: true, left }
                }
            };
            return Effect::Changed;
        }
        _ => return Effect::None,
    };
    match request::step(stage, asked) {
        request::Effect::None => Effect::None,
        request::Effect::Changed => Effect::Changed,
        request::Effect::Ask => Effect::HandOver,
    }
}

#[cfg(test)]
mod tests;
