//! Drafts written here on their way to their account's server, so the person finds them in Drafts
//! on every device. Each save of a draft is uploaded whole: a moment after the save
//! ([`HOLD`](crate::request::HOLD)), so a run of saves goes as one, and only once the server has the
//! save before it, so a draft is on its way at most once at a time. Once the server has it, the copy
//! it takes the place of is deleted from the server as any message deleted for good is, asked again
//! until the server makes it: a save is done when its copy is kept, whatever comes of the old one.
//! Whoever talks to the server takes what is due as [`DraftSave`]s and answers each with a
//! [`SaveOutcome`] ([`MailStore::claim_saves`](crate::MailStore::claim_saves),
//! [`MailStore::answer_save`](crate::MailStore::answer_save)).
//!
//! The copy carries the draft's id (`X-Ore-Draft-ID`), by which sync tells a draft's own copy from
//! any other: one an upload left on the server without Ore hearing so (a try in doubt) is
//! deleted from the server, and one that comes from no draft here is a draft written elsewhere.

use crate::{AccountId, Draft, Flags, MessageId, OutgoingMessage, RemoteMailboxId, RemoteRef, Stage, Stamp};

/// A draft written here whose latest save its server lacks, and why it lacks it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Upload {
    /// The save is on its way: `stamp` makes its copy its own (when it was saved, and its
    /// Message-ID), and `stage` says where uploading it stands.
    Going { stamp: Stamp, stage: Stage },
    /// The server won't keep it, for `why` (too large, say). It stays here as saved, waiting in
    /// the Outbox for the person to open or let go, and goes up again when it is next saved.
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
    /// What makes the copy its own, as [`Upload::stamp`].
    pub stamp: Stamp,
    /// The server's Drafts, where the copy goes.
    pub mailbox: RemoteMailboxId,
    /// How the copy is flagged: as the draft shows here.
    pub flags: Flags,
    /// Which try this is. Past the first, an earlier one may have left a copy on the server: sync
    /// finds it by the draft's id and deletes it.
    pub tries: u32,
}

/// How the server answered a [`DraftSave`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveOutcome {
    /// It keeps the copy under this name.
    Saved(RemoteRef),
    /// It didn't, for a reason that passes: uploaded again, later each time.
    Later,
    /// It won't, ever, for this reason. The draft stays here as it is, and is uploaded again
    /// when it is next saved.
    Refused(String),
}
