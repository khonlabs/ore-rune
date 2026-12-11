//! A scope's mail at a glance, for the page that stands beside the list while no message is open:
//! how much of it waits for the person, who wrote it, and what they kept to come back to.
//!
//! Nothing here hides or reorders mail. The list beside it still shows every message; the glance
//! only counts what the list holds and points into it.

use jiff::Timestamp;

use crate::address::same_email;
use crate::{MailStore, MessageId, Scope};

#[cfg(test)]
mod tests;

/// How many days a glance counts mail by: a week's, the last of them today.
pub const DAYS: usize = 7;

/// When each of the last [`DAYS`] days began where the person is, the oldest first and today
/// last: what a glance counts mail by the day against.
pub type Days = [Timestamp; DAYS];

/// What a scope holds, counted, and the messages worth pointing at.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Glance {
    /// Every message the scope shows.
    pub total: usize,
    /// Those still unread.
    pub unread: usize,
    /// Those the person flagged.
    pub flagged: usize,
    /// Those that came with files.
    pub with_files: usize,
    /// Those that came on each of the last [`DAYS`] days, the oldest first and today last.
    pub by_day: [usize; DAYS],
    /// Who the unread mail is from, whoever wrote last first.
    pub writers: Vec<Writer>,
    /// The unread messages, newest first.
    pub waiting: Vec<MessageId>,
    /// The flagged messages, newest first.
    pub kept: Vec<MessageId>,
    /// The messages that came with files, newest first.
    pub carrying: Vec<MessageId>,
}

/// One person with unread mail in the scope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Writer {
    /// The newest unread message from them: who they are is read from it.
    pub newest: MessageId,
    /// How many unread messages they sent.
    pub unread: usize,
}

impl Glance {
    /// `scope` of `store` at a glance, over the days that began at `days`.
    pub fn of(store: &MailStore, scope: Scope, days: Days) -> Self {
        let mut glance = Self::default();
        // Newest first, as the scope lists them: so are `waiting`, `kept` and `writers`.
        for &id in store.messages_in(scope).iter() {
            let Some(message) = store.message(id) else { continue };
            glance.total += 1;
            if message.has_files() {
                glance.with_files += 1;
                glance.carrying.push(id);
            }
            // The day it came on: the last that had begun by then, if any of them had.
            if let Some(day) = days.iter().rposition(|&began| message.received >= began) {
                glance.by_day[day] += 1;
            }
            if message.is_flagged() {
                glance.flagged += 1;
                glance.kept.push(id);
            }
            if message.is_read() {
                continue;
            }
            glance.unread += 1;
            glance.waiting.push(id);
            let wrote = |writer: &Writer| {
                store.message(writer.newest).is_some_and(|newest| same_email(&newest.from.email, &message.from.email))
            };
            match glance.writers.iter_mut().find(|writer| wrote(writer)) {
                Some(writer) => writer.unread += 1,
                None => glance.writers.push(Writer { newest: id, unread: 1 }),
            }
        }
        glance
    }

    /// How many came today.
    pub fn today(&self) -> usize {
        self.by_day[DAYS - 1]
    }

    /// How many came over the days counted.
    pub fn this_week(&self) -> usize {
        self.by_day.iter().sum()
    }

    /// Whether nothing in the scope waits to be read.
    pub fn is_caught_up(&self) -> bool {
        self.unread == 0
    }
}
