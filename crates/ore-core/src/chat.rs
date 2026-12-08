//! A conversation as a chat: each message a bubble of what its sender wrote, the person's own on
//! one side and everyone else's on the other, under the day they were sent ([`rows`]). The other
//! way to read a conversation is as a thread, each message in full with its history: which the
//! person reads by is theirs to choose ([`ConversationView`]), and so is which end of the chat
//! the newest message is at ([`ChatOrder`]). A transcript of the conversation copies as Markdown
//! ([`transcript`]).

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};

use crate::{MailStore, Message, MessageId, same_email};

/// How long after a message another from the same sender still reads as part of what they were
/// saying: its bubble goes on under the first, without their name again.
pub const RUN_GAP: SignedDuration = SignedDuration::from_mins(10);

/// How the reader shows a conversation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ConversationView {
    /// Each message in full, headers and the history it quotes included, oldest first.
    #[default]
    Thread,
    /// Each message as a bubble of what its sender wrote, under the day it was sent.
    Chat,
}

impl ConversationView {
    /// Every view, in the order the switch between them offers them.
    pub const ALL: [Self; 2] = [Self::Thread, Self::Chat];

    /// What the switch and Settings call it.
    pub fn title(self) -> &'static str {
        match self {
            Self::Thread => "Thread",
            Self::Chat => "Chat",
        }
    }

    /// The name it is kept under. Never changed: a choice an earlier Ore kept reads by it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Thread => "thread",
            Self::Chat => "chat",
        }
    }

    /// The view kept as `name`, if it is one.
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|view| view.name() == name)
    }
}

/// Which end of a chat the newest message is at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ChatOrder {
    /// At the top, as a list of mail has it: what came last is read first.
    #[default]
    NewestFirst,
    /// At the bottom, as a chat app has it.
    OldestFirst,
}

impl ChatOrder {
    /// The order that has the newest message at the top when `newest_first`.
    pub fn newest_first(newest_first: bool) -> Self {
        if newest_first { Self::NewestFirst } else { Self::OldestFirst }
    }

    pub fn is_newest_first(self) -> bool {
        self == Self::NewestFirst
    }
}

/// Which side of a chat a message is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Side {
    /// From someone else.
    Incoming,
    /// From the person: an address of any of their accounts that counts as theirs.
    Outgoing,
}

impl Side {
    /// The side `message` is on: the person's own, sent from any of their accounts (drafts
    /// included), or someone else's.
    pub fn of(store: &MailStore, message: &Message) -> Self {
        let own = store.accounts().iter().any(|account| account.owns(&message.from.email));
        if own { Self::Outgoing } else { Self::Incoming }
    }
}

/// One message of a chat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bubble {
    pub message: MessageId,
    pub side: Side,
    /// Whether it starts a run of its sender's: the first of the day, after someone else's, or
    /// more than [`RUN_GAP`] from the last. It carries their name and face; the rest of the run
    /// goes on under it.
    pub leads: bool,
}

/// A row of a chat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    /// The day the messages under it were sent, where the person is.
    Day(Date),
    Bubble(Bubble),
}

impl Row {
    /// The message it shows, none for a day.
    pub fn message(self) -> Option<MessageId> {
        match self {
            Self::Day(_) => None,
            Self::Bubble(bubble) => Some(bubble.message),
        }
    }
}

/// The rows of a chat of `conversation`, as `order` has it: each day the messages were sent in
/// `zone`, then a bubble for each message sent that day. Messages sent at the same moment keep
/// the conversation's order (oldest first is by id), the newest end flipped as a whole.
pub fn rows(store: &MailStore, conversation: &[MessageId], zone: &TimeZone, order: ChatOrder) -> Vec<Row> {
    let mut messages: Vec<&Message> = conversation.iter().filter_map(|&id| store.message(id)).collect();
    messages.sort_by_key(|m| (m.received, m.id));
    if order.is_newest_first() {
        messages.reverse();
    }
    let mut rows = Vec::with_capacity(messages.len() + 4);
    let mut last: Option<(&Message, Date)> = None;
    for message in messages {
        let day = message.received.to_zoned(zone.clone()).date();
        let same_day = last.is_some_and(|(_, last_day)| last_day == day);
        if !same_day {
            rows.push(Row::Day(day));
        }
        let goes_on = last.is_some_and(|(before, _)| {
            same_day
                && same_email(&before.from.email, &message.from.email)
                && before.received.duration_since(message.received).abs() <= RUN_GAP
        });
        rows.push(Row::Bubble(Bubble { message: message.id, side: Side::of(store, message), leads: !goes_on }));
        last = Some((message, day));
    }
    rows
}

/// `conversation` as a Markdown transcript, oldest first, as Copy as Markdown writes it: its
/// subject as a heading, then each message under its sender's name and when it was sent
/// (`when`), what it says (`said`, Markdown) and the files it came with, apart by a line.
///
/// ```text
/// # Lunch?
///
/// **Ploy Srisuk** · Sat 5 Dec 2026, 09:41
///
/// Noon at the usual place?
///
/// ---
///
/// **Nok Chaiyo** · Sat 5 Dec 2026, 09:50
///
/// See you there.
/// ```
pub fn transcript(
    store: &MailStore,
    conversation: &[MessageId],
    when: impl Fn(Timestamp) -> String,
    said: impl Fn(&Message) -> String,
) -> String {
    let mut messages: Vec<&Message> = conversation.iter().filter_map(|&id| store.message(id)).collect();
    messages.sort_by_key(|m| (m.received, m.id));
    let Some(first) = messages.first() else { return String::new() };
    let mut parts = vec![format!("# {}", first.display_subject())];
    for (n, message) in messages.iter().enumerate() {
        if n > 0 {
            parts.push("---".to_owned());
        }
        parts.push(format!("**{}** · {}", message.from.display_name(), when(message.received)));
        let words = said(message);
        if !words.trim().is_empty() {
            parts.push(words.trim().to_owned());
        }
        let files: Vec<&str> = message.files().map(|file| file.name.as_str()).filter(|n| !n.is_empty()).collect();
        if !files.is_empty() {
            parts.push(format!("*Attached: {}*", files.join(", ")));
        }
    }
    let mut written = parts.join("\n\n");
    written.push('\n');
    written
}

#[cfg(test)]
mod tests;
