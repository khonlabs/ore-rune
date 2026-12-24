//! What the person knows of the conversation open in the reader: which of its messages were new to
//! them as they opened it, and which came into it since.
//!
//! Whether a message is unread doesn't say. Opening a conversation reads it, so all of it is read a
//! moment later, what was new as much as the rest; it is read on their phone as well, and marked
//! unread for them to come back to. So each message is met once ([`Standing`]), as the conversation
//! opens or as the message comes into it, and what it was to them then holds until they leave the
//! conversation, however it is marked meanwhile.
//!
//! What comes in while they have the conversation before them is read as they see it, and what comes
//! while they are away once they are back. A message met before never is: marked unread, it stays so
//! until they open it again.

use std::collections::BTreeMap;
use std::mem;

use crate::{MailStore, MessageId};

/// The conversation open in the reader, as far as the person knows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum OpenConversation {
    /// None is open, or none of the one that is was met yet: kept by an Ore that didn't say, say.
    #[default]
    Unmet,
    /// What each message of it was to them when it was met, those gone from it since kept, as they
    /// may come back.
    Met(BTreeMap<MessageId, Standing>),
}

/// What a message of the open conversation is to the person.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// They knew it: it was read when it was met.
    Known,
    /// It was new to them, and they have had it before them since.
    New,
    /// It came into the conversation, new to them, and they have yet to see it.
    Unseen,
}

/// A message of the open conversation, as it is now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Held {
    pub message: MessageId,
    pub unread: bool,
}

impl Held {
    /// What the conversation of `open`, the message open, holds in `store`: every copy of each of
    /// its messages, as each is marked on its own.
    pub fn with(store: &MailStore, open: MessageId) -> Vec<Self> {
        let held = store.held_in_conversation(open).into_iter().filter_map(|id| store.message(id));
        held.map(|message| Self { message: message.id, unread: !message.is_read() }).collect()
    }
}

/// What happened to the open conversation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The person opened it, holding these, or chose it again: what is unread is new to them.
    Opened(Vec<Held>),
    /// It holds `held` now, and the person has it before them (`seen`), or is elsewhere.
    Holds { held: Vec<Held>, seen: bool },
}

/// What to do about a step.
#[must_use]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    None,
    /// The person sees these for the first time: they are read.
    Read(Vec<MessageId>),
}

impl OpenConversation {
    /// The conversation as the person knew it when they left it ([`met`](Self::met)).
    pub fn taken_up(met: impl IntoIterator<Item = (MessageId, bool)>) -> Self {
        let standing = |new| if new { Standing::New } else { Standing::Known };
        let met: BTreeMap<_, _> = met.into_iter().map(|(message, new)| (message, standing(new))).collect();
        if met.is_empty() { Self::Unmet } else { Self::Met(met) }
    }

    /// The messages the person has had before them, each with whether it was new to them, to take
    /// the conversation up again. One they have yet to see isn't among them: it is met anew.
    pub fn met(&self) -> impl Iterator<Item = (MessageId, bool)> + '_ {
        self.standings().filter(|(_, standing)| *standing != Standing::Unseen).map(|(m, s)| (m, s == Standing::New))
    }

    /// Whether `message` was new to the person as the conversation opened, or came into it since.
    pub fn is_new(&self, message: MessageId) -> bool {
        let Self::Met(met) = self else { return false };
        met.get(&message).is_some_and(|standing| *standing != Standing::Known)
    }

    /// The same with each message called as `now` calls it: one that gave way to another is known as
    /// that one ([`MailStore::goes_on_as`]).
    #[must_use]
    pub fn renamed(&self, now: impl Fn(MessageId) -> MessageId) -> Self {
        match self {
            Self::Unmet => Self::Unmet,
            Self::Met(met) => Self::Met(met.iter().map(|(&message, &standing)| (now(message), standing)).collect()),
        }
    }

    /// Forgets the messages that are `gone` for good, whose ids other messages may be given.
    pub fn forget(&mut self, gone: impl Fn(MessageId) -> bool) {
        if let Self::Met(met) = self {
            met.retain(|message, _| !gone(*message));
        }
    }

    fn standings(&self) -> impl Iterator<Item = (MessageId, Standing)> + '_ {
        let met = match self {
            Self::Unmet => None,
            Self::Met(met) => Some(met),
        };
        met.into_iter().flatten().map(|(&message, &standing)| (message, standing))
    }
}

/// Moves `conversation` on by `event`.
pub fn step(conversation: &mut OpenConversation, event: Event) -> Effect {
    let (mut met, unmet) = match mem::take(conversation) {
        OpenConversation::Unmet => (BTreeMap::new(), true),
        OpenConversation::Met(met) => (met, false),
    };
    let effect = match event {
        Event::Holds { held, seen } if !unmet => {
            for Held { message, unread } in held {
                met.entry(message).or_insert(if unread { Standing::Unseen } else { Standing::Known });
            }
            if seen { see(&mut met) } else { Effect::None }
        }
        // Where it is first met only now, how it is says how it was as it opened.
        Event::Opened(held) | Event::Holds { held, .. } => {
            open(&mut met, held);
            Effect::None
        }
    };
    *conversation = OpenConversation::Met(met);
    effect
}

/// The person opened the conversation, holding `held`, and has all of it before them.
fn open(met: &mut BTreeMap<MessageId, Standing>, held: Vec<Held>) {
    for Held { message, unread } in held {
        let standing = met.entry(message).or_insert(Standing::Known);
        if unread || *standing == Standing::Unseen {
            *standing = Standing::New;
        }
    }
}

/// The person has before them all that came: what they haven't seen yet is to be read.
fn see(met: &mut BTreeMap<MessageId, Standing>) -> Effect {
    let mut read = Vec::new();
    for (message, standing) in met {
        if *standing == Standing::Unseen {
            *standing = Standing::New;
            read.push(*message);
        }
    }
    if read.is_empty() { Effect::None } else { Effect::Read(read) }
}

#[cfg(test)]
mod tests;
