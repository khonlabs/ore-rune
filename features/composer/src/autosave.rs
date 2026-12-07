//! When a composer keeps its draft, as an explicit state machine: a moment after the person stops
//! typing, and every few seconds while they type on, so a long stretch of writing is never all at
//! risk. Leaving the composer keeps at once what isn't kept yet.

/// Seconds without an edit after which the draft is kept.
pub(crate) const PAUSE: f64 = 0.5;
/// The most seconds an edit waits to be kept while editing goes on.
pub(crate) const LONGEST: f64 = 5.0;

/// Whether a composer's draft is kept as it stands.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum Saving {
    /// Kept as it stands, or opened that way: nothing to keep.
    #[default]
    Saved,
    /// Changed since it was last kept: first at `since`, last at `last`, on the window's clock.
    Edited { since: f64, last: f64 },
}

/// What happens to a draft.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Event {
    /// The person changed it at `now`.
    Edited { now: f64 },
    /// The clock reached `now`.
    Tick { now: f64 },
    /// Its composer is leaving it, closing or sending it or the window quitting.
    Leave,
    /// It moved to another account or address because the one it was from went: kept at once in
    /// its new place.
    Moved,
}

/// What to do about it.
#[must_use]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Effect {
    /// Nothing yet.
    None,
    /// Keep the draft as it stands.
    Save,
}

impl Saving {
    pub(crate) fn step(&mut self, event: Event) -> Effect {
        match (*self, event) {
            (Self::Saved, Event::Edited { now }) => {
                *self = Self::Edited { since: now, last: now };
                Effect::None
            }
            (Self::Edited { since, .. }, Event::Edited { now }) => {
                *self = Self::Edited { since, last: now };
                Effect::None
            }
            (Self::Edited { .. }, Event::Tick { now }) if self.due().is_some_and(|due| now >= due) => {
                *self = Self::Saved;
                Effect::Save
            }
            (Self::Edited { .. }, Event::Leave) | (_, Event::Moved) => {
                *self = Self::Saved;
                Effect::Save
            }
            (Self::Saved, Event::Tick { .. } | Event::Leave) | (Self::Edited { .. }, Event::Tick { .. }) => {
                Effect::None
            }
        }
    }

    /// When the draft is next to be kept: once the person pauses, or has gone on long enough.
    pub(crate) fn due(self) -> Option<f64> {
        match self {
            Self::Saved => None,
            Self::Edited { since, last } => Some((last + PAUSE).min(since + LONGEST)),
        }
    }
}

#[cfg(test)]
mod tests;
