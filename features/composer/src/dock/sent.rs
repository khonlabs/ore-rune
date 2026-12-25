//! The composers whose messages were sent, each kept as the person left it while its message is in the
//! outbox. One that comes back, taken back by Undo, or to be changed as it waits for its time or wouldn't
//! go, opens as it was: where it was written and how large, the caret in its place, answering as it did,
//! with all ⌘Z takes back there.

use ore_core::{Draft, DraftId};

use super::{Composer, ComposerId, Dock, Seat, Shown};
use crate::dropping::Held;

/// A composer whose message was sent.
#[derive(Debug)]
pub(super) struct Sent {
    pub(super) composer: Composer,
    /// Whether it filled the window.
    filled: bool,
}

impl Sent {
    fn draft(&self) -> Option<&Draft> {
        self.composer.writing().map(|writing| &writing.draft)
    }

    fn is_of(&self, draft: &DraftId) -> bool {
        self.draft().is_some_and(|sent| sent.id == *draft)
    }
}

impl Dock {
    /// Takes composer `id`, whose message is sent, out of the dock, and gives that message. What it asked, when
    /// to send it say, is answered by that.
    pub(crate) fn send_off(&mut self, id: ComposerId) -> Option<Draft> {
        let filled = self.shown == Shown::FullSize(id);
        let mut composer = self.remove(id)?;
        composer.questions.settle();
        composer.held = Held::default();
        let sent = Sent { composer, filled };
        let draft = sent.draft().cloned();
        self.sent.push(sent);
        draft
    }

    /// Puts the composer that sent `draft` back as it was, in front and in its place among the others: none
    /// where no composer here did.
    pub(crate) fn take_back(&mut self, draft: &Draft) -> Option<ComposerId> {
        let at = self.sent.iter().position(|sent| sent.is_of(&draft.id))?;
        let Sent { mut composer, filled } = self.sent.remove(at);
        let (id, seat) = (composer.id, composer.seat);
        if let Some(writing) = composer.writing_mut() {
            writing.come_back(draft.clone());
            writing.comes_up = seat == Seat::Inline;
        }
        self.composers.insert(self.composers.partition_point(|open| open.id < id), composer);
        self.bring_forward(id);
        if filled {
            self.shown = Shown::FullSize(id);
        }
        Some(id)
    }

    /// The drafts composers sent that may still come back.
    pub(crate) fn sent(&self) -> impl Iterator<Item = &DraftId> {
        self.sent.iter().filter_map(|sent| Some(&sent.draft()?.id))
    }

    /// Lets go of the composer that sent `draft`: it can't come back any more.
    pub(crate) fn forget_sent(&mut self, draft: &DraftId) {
        self.sent.retain(|sent| !sent.is_of(draft));
    }
}

#[cfg(test)]
mod tests;
