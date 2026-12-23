//! How far Ore has read a folder of an Outlook account, as the sync cursor holds it: written for the
//! store to keep, and read back by the next sync ([`reading`](super::reading)).
//!
//! What a cursor says may only be added to, each addition read as nothing where an older Ore left it
//! out. One that can't be read has the folder listed again as if for the first time, and old mail Ore
//! lacks taken for mail that came.

use ore_core::{SyncCursor, Timestamp};
use serde::{Deserialize, Serialize};

/// What a cursor this session writes starts with.
const VERSION: &str = "graph1:";

/// How many of a folder's newest messages its first read lists: a list's worth several times over.
/// Older ones are read back when asked for.
pub(super) const FIRST_READ: usize = 200;

/// How far Ore has read a folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Cursor {
    /// When the oldest message read came, in seconds since 1970: everything from there to the
    /// present is the folder's mail here. None while none has been read.
    pub back: Option<i64>,
    pub phase: Phase,
    /// The messages the last page of a round named that are yet to be asked for by their ids, before
    /// the folder is read on.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub named: Vec<String>,
    /// What the folder's rounds tell of.
    #[serde(default)]
    pub telling: Telling,
}

/// What reading a folder on does next.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Phase {
    /// Lists the folder's newest mail, `left` more messages before the first round.
    Listing { left: usize },
    /// Goes on with the first round at `link`; starts it, without one.
    FirstRound { link: Option<String> },
    /// Looks for the messages the folder holds here, by their ids, past `after` (from the first,
    /// without one), before the rounds go on at `next`, where the first round ended.
    Sweeping { after: Option<String>, next: String },
    /// Goes on within a round at `link`, its next page.
    Round { link: String },
    /// The folder is read up to the present: the next round starts at `link`.
    Rounds { link: String },
}

/// What a folder's rounds were started to tell of, which each link keeps: Graph names a message only
/// as one of the fields a round was started for changes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Telling {
    /// How its messages are flagged.
    #[default]
    Flags,
    /// That, and whatever is written on in a draft.
    Drafts,
}

impl Telling {
    /// The fields a round that tells of this is started for: enough to set the flags of a message Ore
    /// holds, and to tell whether one it lacks is the folder's mail here.
    pub fn fields(self) -> &'static str {
        match self {
            Self::Flags => "receivedDateTime,isRead,isDraft,flag",
            Self::Drafts => "receivedDateTime,isRead,isDraft,flag,changeKey",
        }
    }
}

impl Cursor {
    /// A folder read for the first time.
    pub fn first() -> Self {
        Self { back: None, phase: Phase::Listing { left: FIRST_READ }, named: Vec::new(), telling: Telling::Flags }
    }

    /// The cursor `cursor` writes, when this session wrote it.
    pub fn of(cursor: &SyncCursor) -> Option<Self> {
        serde_json::from_str(cursor.as_str().strip_prefix(VERSION)?).ok()
    }

    #[expect(clippy::expect_used, reason = "a cursor is numbers, strings and plain enums, which JSON always holds")]
    pub fn write(&self) -> SyncCursor {
        let json = serde_json::to_string(self).expect("a cursor is plain data");
        SyncCursor::new(format!("{VERSION}{json}"))
    }

    /// Whether the folder is read up to the present.
    pub fn has_caught_up(&self) -> bool {
        self.named.is_empty() && matches!(self.phase, Phase::Rounds { .. })
    }

    /// Whether a message that came at `received` is the folder's mail here, the folder read back to
    /// its oldest message or not (`reached_end`).
    pub fn holds(&self, received: Timestamp, reached_end: bool) -> bool {
        reached_end || self.back.is_none_or(|back| received.as_second() >= back)
    }
}

#[cfg(test)]
mod tests;
