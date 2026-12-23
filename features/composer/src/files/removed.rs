//! The files the person took off a message, for ⌘Z to give back. Each comes back while the message reads as
//! it did when the file was taken off: what they typed after that is taken back first, by the field it was
//! typed in, as it was done last.

use ore_core::formatting::Formatting;
use ore_core::{OutgoingAttachment, OutgoingMessage};

/// The files taken off, last last, and those given back since, for ⇧⌘Z to take off again.
#[derive(Debug, Default)]
pub(crate) struct Removed {
    taken: Vec<Taken>,
    given_back: Vec<Taken>,
}

/// A file taken off a message.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Taken {
    pub(crate) file: OutgoingAttachment,
    /// Its place among the message's files.
    pub(crate) index: usize,
    /// What the message read then.
    pub(crate) says: Says,
}

/// What a message's fields hold.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Says {
    pub(crate) fields: [String; 5],
    pub(crate) formatting: Formatting,
}

impl Removed {
    /// `taken` was taken off. The first ones go once those kept come to more than a message carries: they
    /// are in memory only for this.
    pub(crate) fn add(&mut self, taken: Taken) {
        self.given_back.clear();
        self.taken.push(taken);
        while self.taken.len() > 1 && self.size() > OutgoingMessage::MOST_FILES {
            self.taken.remove(0);
        }
    }

    /// The file ⌘Z gives back, the message reading `says`: none when the last thing done isn't taking
    /// one off.
    pub(crate) fn undo(&mut self, says: &Says) -> Option<Taken> {
        let taken = self.taken.pop_if(|taken| taken.says == *says)?;
        self.given_back.push(taken.clone());
        Some(taken)
    }

    /// The file ⇧⌘Z takes off again, the message reading `says`: none when the last thing done isn't
    /// giving one back.
    pub(crate) fn redo(&mut self, says: &Says) -> Option<Taken> {
        let taken = self.given_back.pop_if(|taken| taken.says == *says)?;
        self.taken.push(taken.clone());
        Some(taken)
    }

    fn size(&self) -> u64 {
        self.taken.iter().map(|taken| taken.file.data.len() as u64).sum()
    }
}

#[cfg(test)]
mod tests;
