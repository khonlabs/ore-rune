//! Drafts written here on their way to their account's server, so the person finds them in Drafts
//! on every device. Each save of a draft is uploaded whole: a while after the save ([`Hold`]), so a
//! run of saves goes as one, and only once the server has the save before it, so a draft is on its
//! way at most once at a time. Once the server has it, the copy it takes the place of is let go of
//! ([`Work::LetGo`](crate::Work::LetGo)), asked again until the server makes it: a save is done when
//! its copy is kept, whatever comes of the old one, which stays if it was sent or written on
//! elsewhere. Whoever talks to the server takes what is due as [`DraftSave`]s and answers each with a
//! [`SaveOutcome`] ([`MailStore::claim_saves`](crate::MailStore::claim_saves),
//! [`MailStore::answer_save`](crate::MailStore::answer_save)).
//!
//! The copy carries the draft's id (`X-Ore-Draft-ID`) and a Message-ID each try has to itself
//! ([`UploadTry`]), by which sync tells a draft's own copy from any other: one an upload left on the
//! server without Ore hearing so (a try in doubt) is deleted from the server, and one that comes from
//! no draft here is a draft written elsewhere.

use jiff::{SignedDuration, Timestamp};

use crate::request::HOLD;
use crate::{
    AccountId, Draft, DraftId, DraftVersion, Flags, MessageId, OutgoingMessage, RemoteMailboxId, RemoteRef, Stage,
    Stamp, Wording,
};

/// A draft written here whose latest save its server lacks, and why it lacks it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Upload {
    /// The save is on its way: `stamp` makes its copy its own (when it was saved, and its
    /// Message-ID), `hold` says what it waits for before it goes, and `stage` where uploading it
    /// stands.
    Going { stamp: Stamp, hold: Hold, stage: Stage },
    /// The server won't keep it, for `why` (too large, say), or would take none that large. It stays
    /// here as saved, waiting in the Outbox for the person to open or let go, and goes up again when
    /// it is next saved, unless it is as large as before.
    Refused { why: String },
}

impl Upload {
    /// Where uploading the save stands while it is on its way; none once the server refused it.
    pub fn stage(&self) -> Option<Stage> {
        match self {
            Self::Going { stage, .. } => Some(*stage),
            Self::Refused { .. } => None,
        }
    }
}

/// What the save of a draft waits for before it is uploaded, for the saves after it to go with it.
/// As a draft goes up whole, one with a film attached would send the film again at every pause in
/// writing: the more there is to send, the longer it waits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hold {
    /// The person is writing it. `since` is when the first save was made that its server wasn't
    /// sent, or when it was sent the last one: who never stops writing has it kept there all the
    /// same, so many times the hold after that.
    Writing { since: Timestamp },
    /// The person is done with it for now, its composer closed: it waits for nothing.
    Done,
}

/// How long a draft waits for each megabyte it comes to.
const HOLD_FOR_EACH_MB: SignedDuration = SignedDuration::from_secs(5);
/// The longest a draft waits after a save, however large.
const LONGEST_HOLD: SignedDuration = SignedDuration::from_mins(5);
/// How many holds a draft waits for the person to stop writing, and the least that comes to.
const HOLDS_WAITED: i32 = 3;
const LEAST_WAITED: SignedDuration = SignedDuration::from_mins(1);

impl Hold {
    /// The hold once the draft is saved again, at `now`: the person is writing it, and has been
    /// since before if they were.
    pub(crate) fn goes_on(self, now: Timestamp) -> Self {
        match self {
            Self::Writing { .. } => self,
            Self::Done => Self::Writing { since: now },
        }
    }

    /// The hold once the draft's latest save is handed out, at `now`.
    pub(crate) fn handed_out(self, now: Timestamp) -> Self {
        match self {
            Self::Writing { .. } => Self::Writing { since: now },
            Self::Done => Self::Done,
        }
    }

    /// Until when a save made at `saved` waits, of a draft that comes to `size` bytes.
    pub(crate) fn until(self, saved: Timestamp, size: u64) -> Timestamp {
        match self {
            Self::Writing { since } => {
                let hold = hold_for(size);
                (saved + hold).min(since + (hold * HOLDS_WAITED).max(LEAST_WAITED))
            }
            Self::Done => saved,
        }
    }
}

/// How long the save of a draft that comes to `size` bytes waits for the next one.
fn hold_for(size: u64) -> SignedDuration {
    let megabytes = i32::try_from(size / 1_000_000).unwrap_or(i32::MAX);
    HOLD_FOR_EACH_MB.checked_mul(megabytes).unwrap_or(LONGEST_HOLD).clamp(HOLD, LONGEST_HOLD)
}

/// Whether a draft that comes to `size` bytes waits no longer than any other change does. A larger
/// one isn't sent whenever the person looks at another app and comes back to go on writing.
pub(crate) fn is_light(size: u64) -> bool {
    hold_for(size) == HOLD
}

/// A draft written here that its server refused to keep, as the Outbox lists it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RefusedDraft<'a> {
    /// The message the draft is filed as here.
    pub message: MessageId,
    pub draft: &'a Draft,
    /// Why the server refused it, as it said.
    pub why: &'a str,
}

/// One save of a draft to upload to its account's server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DraftSave {
    pub account: AccountId,
    /// The message the draft is filed as here.
    pub message: MessageId,
    /// What the copy says: the draft as it was saved, addressed to what its fields name.
    pub copy: OutgoingMessage,
    /// The save's own stamp, by which its answer is known ([`stamp_of_try`](Self::stamp_of_try) is what
    /// the copy goes with).
    pub stamp: Stamp,
    /// The server's Drafts, where the copy goes.
    pub mailbox: RemoteMailboxId,
    /// How the copy is flagged: as the draft shows here.
    pub flags: Flags,
    /// Which try this is. Past the first, an earlier one may have left a copy on the server, which
    /// goes once sync finds it ([`UploadTry`]).
    pub tries: u32,
}

impl DraftSave {
    /// What makes the copy this try leaves its own: another than any other try's, for a copy whose try
    /// was never answered to be told from one whose was.
    pub fn stamp_of_try(&self) -> Stamp {
        self.stamp.of_try(self.tries)
    }

    /// This try, where the draft is known by its id.
    pub(crate) fn as_try(&self) -> Option<UploadTry> {
        let message_id = self.stamp_of_try().message_id(&self.copy.from.email);
        Some(UploadTry { account: self.account, draft: self.copy.draft.clone()?, message_id })
    }
}

/// One try at uploading a draft written here: what the copy it may have left on the account's server
/// is known by.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UploadTry {
    pub account: AccountId,
    /// The draft, whose id its every copy carries, where the server keeps that.
    pub draft: DraftId,
    /// The Message-ID the try's copy alone was sent with; empty where Ore didn't keep it yet.
    pub message_id: String,
}

/// A draft's copy as its server keeps it once it was uploaded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedCopy {
    /// What the server calls it.
    pub reference: RemoteRef,
    /// Which version of it that is, and how the server words what it says, of a server that changes
    /// drafts in place: what it says otherwise later was written elsewhere. None where a draft that
    /// changes is named anew, or when the server wouldn't say.
    pub version: Option<DraftVersion>,
    pub wording: Option<Wording>,
}

impl From<RemoteRef> for SavedCopy {
    /// The copy of which nothing is known but its name.
    fn from(reference: RemoteRef) -> Self {
        Self { reference, version: None, wording: None }
    }
}

/// How the server answered a [`DraftSave`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveOutcome {
    /// It keeps this copy.
    Saved(SavedCopy),
    /// It didn't, for a reason that passes: uploaded again, later each time.
    Later,
    /// It won't, ever, for this reason. The draft stays here as it is, and is uploaded again
    /// when it is next saved.
    Refused(String),
}

#[cfg(test)]
mod tests;
