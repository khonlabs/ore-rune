//! A scope's mail at a glance, for the page that stands beside the list while no message is open:
//! how much of it waits for the person, who wrote it, and what they kept to come back to.
//!
//! Nothing here hides or reorders mail. The list beside it still shows every message; the glance
//! only counts what the list holds and points into it.

use foldhash::HashMap;
use jiff::Timestamp;

use crate::address::email_key;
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
    /// Those that came on each of the last [`DAYS`] days, the oldest first and today last.
    pub by_day: [usize; DAYS],
    /// Who the unread mail is from, whoever wrote last first.
    pub writers: Vec<Writer>,
    /// The messages the person flagged, newest first.
    pub flagged: Vec<MessageId>,
    /// The messages that came with files, newest first.
    pub with_files: Vec<MessageId>,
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
        let mut glance = Self { total: store.count(scope), ..Self::default() };
        // Each writer's place among the writers, by their address.
        let mut wrote: HashMap<String, usize> = HashMap::default();
        // Newest first, as the scope lists them: so is all it points at.
        for message in store.messages_in(scope).into_iter().filter_map(|id| store.message(id)) {
            // The day it came on: the last that had begun by then, if any of them had.
            if let Some(day) = days.iter().rposition(|&began| message.received >= began) {
                glance.by_day[day] += 1;
            }
            if message.has_files() {
                glance.with_files.push(message.id);
            }
            if message.is_flagged() {
                glance.flagged.push(message.id);
            }
            if !message.is_read() {
                glance.unread += 1;
                let writer = *wrote.entry(email_key(&message.from.email)).or_insert(glance.writers.len());
                match glance.writers.get_mut(writer) {
                    Some(writer) => writer.unread += 1,
                    None => glance.writers.push(Writer { newest: message.id, unread: 1 }),
                }
            }
        }
        glance
    }

    /// How many came today.
    pub fn today(&self) -> usize {
        self.by_day[DAYS - 1]
    }

    /// Whether nothing in the scope waits to be read.
    pub fn is_caught_up(&self) -> bool {
        self.unread == 0
    }
}
