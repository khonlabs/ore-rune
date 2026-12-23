//! The messages waiting for an account's server to give them, in the order they go: the sources the
//! person asked for, the messages someone waits for now, those shown already but read again, then
//! those fetched ahead.

use ore_core::MessageId;

/// Who wants a message downloaded, and what of it: who goes first, first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Wanted {
    /// The person, who saves it or forwards it as a file: its source, as its server keeps it.
    Source,
    /// The reader, which shows it now, or a composer, which answers it.
    Now,
    /// The reader, which shows it already from what an earlier Ore made of it.
    Again,
    /// No one yet: new mail, fetched ahead so that it opens at once, and offline.
    Ahead,
}

impl Wanted {
    /// Whether someone waits for it: it can't be shown, answered or saved till it comes.
    pub(super) fn is_waited_for(self) -> bool {
        matches!(self, Self::Source | Self::Now)
    }
}

/// A message asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Ask {
    pub(super) message: MessageId,
    pub(super) wanted: Wanted,
}

impl Ask {
    /// Whether one download answers both: of the same message, both its source or neither.
    pub(super) fn is_met_by(self, other: Self) -> bool {
        self.message == other.message && (self.wanted == Wanted::Source) == (other.wanted == Wanted::Source)
    }
}

/// What waits, in the order it goes.
#[derive(Debug, Default)]
pub(super) struct Queue(Vec<Ask>);

impl Queue {
    /// `ask` waits its turn: after all wanted sooner or as it is, but for what is wanted now, the
    /// latest of which goes first. A message waiting already waits once, as whoever wants it
    /// soonest does.
    pub(super) fn add(&mut self, ask: Ask) {
        if let Some(at) = self.0.iter().position(|waiting| waiting.is_met_by(ask)) {
            let waiting = self.0[at].wanted;
            if waiting < ask.wanted || (waiting == ask.wanted && waiting != Wanted::Now) {
                return;
            }
            self.0.remove(at);
        }
        let goes_before = |waiting: &Ask| match ask.wanted {
            Wanted::Now => waiting.wanted < Wanted::Now,
            wanted => waiting.wanted <= wanted,
        };
        self.0.insert(self.0.partition_point(goes_before), ask);
    }

    /// `ask`, taken and not had, waits first of those wanted as it is.
    pub(super) fn put_back(&mut self, ask: Ask) {
        if !self.0.iter().any(|waiting| waiting.is_met_by(ask)) {
            self.0.insert(self.0.partition_point(|waiting| waiting.wanted < ask.wanted), ask);
        }
    }

    /// Each that waits.
    pub(super) fn iter_mut(&mut self) -> impl Iterator<Item = &mut Ask> {
        self.0.iter_mut()
    }

    /// Whether one `of` picks waits.
    pub(super) fn has(&self, of: impl Fn(&Ask) -> bool) -> bool {
        self.0.iter().any(of)
    }

    /// The first `of` picks, which waits no longer.
    pub(super) fn take(&mut self, of: impl Fn(&Ask) -> bool) -> Option<Ask> {
        let at = self.0.iter().position(of)?;
        Some(self.0.remove(at))
    }

    /// All `of` picks, which wait no longer, in the order they would have gone.
    pub(super) fn take_all(&mut self, of: impl Fn(&Ask) -> bool) -> Vec<Ask> {
        self.0.extract_if(.., |ask| of(ask)).collect()
    }
}

#[cfg(test)]
mod tests;
