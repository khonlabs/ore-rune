//! How closely an account's calendars are followed. Their service tells Ore of no change unasked, so
//! while the person sees them it is asked every so often, as a mail server that says nothing is
//! ([`Pace`]); while they don't, the full passes do.

use ore_core::Timestamp;

use crate::Pace;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Attention {
    /// Nobody sees the calendars.
    Away,
    /// The person sees them: what changed is asked for at `next`, and each `pace` after.
    Looking { pace: Pace, next: Timestamp },
}

impl Attention {
    /// The calendars are seen at `now`, and followed at `pace`; none when they no longer are. One who
    /// just came to them, or closer, is shown what changed at once.
    pub fn turn(&mut self, pace: Option<Pace>, now: Timestamp) {
        *self = match (*self, pace) {
            (_, None) => Self::Away,
            (Self::Looking { pace: before, next }, Some(pace)) if pace >= before => {
                // No longer than the pace, should the clock have been set back.
                Self::Looking { pace, next: next.min(now + pace.wait()) }
            }
            (_, Some(pace)) => Self::Looking { pace, next: now },
        };
    }

    /// What changed is being asked for at `now`.
    pub fn looked(&mut self, now: Timestamp) {
        if let Self::Looking { pace, next } = self {
            *next = now + pace.wait();
        }
    }

    /// When what changed is to be asked for next.
    pub fn next(&self) -> Option<Timestamp> {
        match self {
            Self::Away => None,
            Self::Looking { next, .. } => Some(*next),
        }
    }
}
