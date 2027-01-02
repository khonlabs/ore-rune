//! When the pages take in the pictures that came: those that come close together, together.
//!
//! A picture that comes has its page laid out and drawn again whole, which for a long one is more than a
//! frame's work; and a shop's sixty come within a second or two of each other. Each drawn as it came,
//! they would hold up frame after frame. So the first is drawn at once, and those after it ten times a
//! second, until no more are on their way.

use std::time::Duration;

use rune::time::Instant;

/// The longest a picture that came waits to be drawn: no time to who reads the page.
pub(super) const TOGETHER: Duration = Duration::from_millis(100);

/// How far the pages have taken in the pictures that came.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Pace {
    /// All of them are drawn, the last as of then.
    Drawn { at: Instant },
    /// Some came since: they are drawn by then, with those that come meanwhile.
    Held { until: Instant },
}

impl Pace {
    /// At `now`, whether pictures `came` since the last step, or were found not to, and whether `more`
    /// are on their way. True when the pages are to be drawn with all that came.
    pub(super) fn step(&mut self, came: bool, more: bool, now: Instant) -> bool {
        let until = match *self {
            Self::Drawn { .. } if !came => return false,
            Self::Drawn { at } => at + TOGETHER,
            Self::Held { until } => until,
        };
        let draws = !more || now >= until;
        *self = if draws { Self::Drawn { at: now } } else { Self::Held { until } };
        draws
    }

    /// When pictures that came are to be drawn, where some wait.
    pub(super) fn next_due(&self) -> Option<Instant> {
        match *self {
            Self::Drawn { .. } => None,
            Self::Held { until } => Some(until),
        }
    }
}

#[cfg(test)]
mod tests;
