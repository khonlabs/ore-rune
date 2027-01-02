//! Snoozed mail on disk: one `snooze` row for each message snoozed, saying when it comes back. It
//! goes with its message.

use ore_core::{MessageId, Timestamp};
use rusqlite::Connection;

use crate::codec::{id, micros, timestamp};
use crate::rows::Record;
use crate::{Error, rows};

/// When the message comes back, or that it isn't snoozed.
pub(crate) fn save(record: &Record<'_, '_>, until: Option<Timestamp>) -> Result<(), Error> {
    match until {
        Some(until) => record.put("snooze", &[("until", &micros(until))]),
        None => record.remove("snooze"),
    }
}

/// When each snoozed message comes back, by message.
pub(crate) fn load(connection: &Connection) -> Result<Vec<(MessageId, Timestamp)>, Error> {
    rows::read(connection, "SELECT message, until FROM snooze ORDER BY message", |row| {
        Ok((MessageId(id(row.get(0)?)?), timestamp(row.get(1)?)?))
    })
}

#[cfg(test)]
mod tests;
