//! When a composer keeps its draft, as an explicit state machine: a moment after the person stops
//! typing, and every few seconds while they type on, so a long stretch of writing is never all at
//! risk. Leaving the composer keeps at once what isn't kept yet. While its account has no Drafts to
//! keep it in, what changed waits, and is kept as soon as there is one, or with the next change made
//! once it goes from an account that has one. Gone from Drafts by other hands, sent from the
//! person's phone say, it isn't put back there unasked: they say whether to go on with it, unless it
//! comes back by itself, its deletion undone.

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
    /// Changed since it was last kept, and there was nowhere to keep it.
    Unkept,
    /// What was kept left Drafts, and not by its composer: deleted, or sent or written over
    /// elsewhere. Whether it was `changed` here since it was last kept: that much is only here.
    Left { changed: bool },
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
    /// Ore changed it, not the person: it moved to another account or address because the one it
    /// was from went, or came to carry the files of the message it forwards. Kept at once, as no
    /// typing is waited for, unless what was kept of it left.
    Changed,
    /// It was to be kept, and there is nowhere: its account has no Drafts.
    NowhereToKeep,
    /// There is somewhere to keep it now.
    SomewhereToKeep,
    /// What was kept of it left Drafts, and not by its composer.
    Left,
    /// What had left is in Drafts again: the person undid deleting it, say.
    Back,
    /// The person goes on with it though it had left Drafts.
    GoOn,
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
            // Kept nowhere yet, it is tried again as any edit is: it may be what gave it somewhere,
            // the person picking another account to send from.
            (Self::Saved | Self::Unkept, Event::Edited { now }) => {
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
            // Left, it is put back for what the person wrote since alone: the rest was dealt with
            // where it was sent or deleted.
            (Self::Edited { .. } | Self::Unkept | Self::Left { changed: true }, Event::Leave)
            | (Self::Unkept, Event::SomewhereToKeep)
            | (Self::Left { .. }, Event::GoOn)
            | (Self::Left { changed: true }, Event::Back)
            | (Self::Saved | Self::Edited { .. } | Self::Unkept, Event::Changed) => {
                *self = Self::Saved;
                Effect::Save
            }
            (_, Event::NowhereToKeep) => {
                *self = Self::Unkept;
                Effect::None
            }
            (Self::Saved, Event::Left) => {
                *self = Self::Left { changed: false };
                Effect::None
            }
            (Self::Edited { .. }, Event::Left) | (Self::Left { .. }, Event::Edited { .. } | Event::Changed) => {
                *self = Self::Left { changed: true };
                Effect::None
            }
            (Self::Left { changed: false }, Event::Back) => {
                *self = Self::Saved;
                Effect::None
            }
            (Self::Saved | Self::Left { changed: false }, Event::Leave)
            | (_, Event::Tick { .. })
            | (Self::Saved | Self::Edited { .. } | Self::Left { .. }, Event::SomewhereToKeep)
            | (Self::Unkept | Self::Left { .. }, Event::Left)
            | (Self::Saved | Self::Edited { .. } | Self::Unkept, Event::GoOn | Event::Back) => Effect::None,
        }
    }

    /// When the draft is next to be kept: once the person pauses, or has gone on long enough.
    pub(crate) fn due(self) -> Option<f64> {
        match self {
            Self::Saved | Self::Unkept | Self::Left { .. } => None,
            Self::Edited { since, last } => Some((last + PAUSE).min(since + LONGEST)),
        }
    }
}

#[cfg(test)]
mod tests;
