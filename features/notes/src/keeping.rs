//! When a note is handed over to be kept: a moment after the person stops writing in it, so that
//! a word isn't written to the disk a letter at a time, and never later than a while after they
//! began, however long they go on.

/// How long after the last change a note is kept, and how long after the first at most, in
/// seconds.
const PAUSE: f64 = 0.8;
const LONGEST: f64 = 5.0;

/// Where keeping one note stands.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum Keeping {
    /// It is kept as it reads.
    #[default]
    Kept,
    /// It changed, `since` then, and is kept at `due`.
    Changed { since: f64, due: f64 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Event {
    /// The person wrote in it at `now`.
    Written { now: f64 },
    /// The window looks what is due at `now`.
    Looked { now: f64 },
    /// The person leaves it: it isn't waited for.
    Left,
}

/// Moves `keeping` on by `event`. True when the note is to be kept now.
pub(crate) fn step(keeping: &mut Keeping, event: Event) -> bool {
    match (*keeping, event) {
        (Keeping::Kept, Event::Written { now }) => {
            *keeping = Keeping::Changed { since: now, due: now + PAUSE };
            false
        }
        (Keeping::Changed { since, .. }, Event::Written { now }) => {
            *keeping = Keeping::Changed { since, due: (now + PAUSE).min(since + LONGEST) };
            false
        }
        (Keeping::Changed { due, .. }, Event::Looked { now }) if now < due => false,
        (Keeping::Changed { .. }, Event::Looked { .. } | Event::Left) => {
            *keeping = Keeping::Kept;
            true
        }
        (Keeping::Kept, Event::Looked { .. } | Event::Left) => false,
    }
}

impl Keeping {
    pub(crate) fn due(self) -> Option<f64> {
        match self {
            Self::Kept => None,
            Self::Changed { due, .. } => Some(due),
        }
    }
}

#[cfg(test)]
mod tests;
