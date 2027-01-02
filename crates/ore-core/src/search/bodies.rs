//! Where search finds the words of bodies. The store keeps no bodies, so whatever keeps them
//! answers for them: an index on disk, or texts in hand.

use foldhash::HashMap;

use super::text::{Folded, Needle};
use crate::MessageId;

/// The words of each message's body, or of its preview until its body comes, as search looks
/// for them.
pub trait BodyIndex: Sync {
    /// Whether `message`'s body, or its preview while it has none, has `needle` where the
    /// needle's [`Reach`](super::Reach) allows.
    fn has(&self, message: MessageId, needle: &Needle) -> bool;
}

/// Bodies in hand, folded once: the index of a store held in memory, and what an index kept
/// elsewhere must answer as.
#[derive(Clone, Debug, Default)]
pub struct BodyTexts {
    texts: HashMap<MessageId, Folded>,
}

impl BodyTexts {
    /// Takes `text` as what `message`'s body says, in place of what it said before.
    pub fn insert(&mut self, message: MessageId, text: &str) {
        self.texts.insert(message, Folded::new(text));
    }
}

impl BodyIndex for BodyTexts {
    fn has(&self, message: MessageId, needle: &Needle) -> bool {
        self.texts.get(&message).is_some_and(|text| text.contains(needle))
    }
}

/// What an index kept elsewhere found, needle by needle: the messages whose body, or preview
/// while they have none, holds it. Looked up ahead of a search for the needles its
/// [`Matcher`](super::Matcher) looks for in bodies, it answers as [`BodyTexts`] would.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BodyHits {
    hits: HashMap<Needle, Messages>,
}

impl BodyHits {
    /// Takes `messages` as every message holding `needle`.
    pub fn insert(&mut self, needle: Needle, messages: impl IntoIterator<Item = MessageId>) {
        self.hits.insert(needle, messages.into_iter().collect());
    }
}

impl BodyIndex for BodyHits {
    /// A needle that wasn't looked up is in no body.
    fn has(&self, message: MessageId, needle: &Needle) -> bool {
        self.hits.get(needle).is_some_and(|messages| messages.contains(message))
    }
}

/// A set of messages, a bit for each. Their ids are given out one after another, so the bits lie close
/// together: 34,000 messages with a common word take 18 KB, where a set of their ids takes 590.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Messages {
    /// The bits of 64 ids in a row, by `id / 64`; none where no message has one of them.
    bits: HashMap<u64, u64>,
}

impl Messages {
    fn contains(&self, MessageId(id): MessageId) -> bool {
        self.bits.get(&(id / 64)).is_some_and(|bits| bits >> (id % 64) & 1 == 1)
    }
}

impl FromIterator<MessageId> for Messages {
    fn from_iter<T: IntoIterator<Item = MessageId>>(messages: T) -> Self {
        let mut bits = HashMap::default();
        for MessageId(id) in messages {
            *bits.entry(id / 64).or_default() |= 1 << (id % 64);
        }
        Self { bits }
    }
}

#[cfg(test)]
mod tests;
