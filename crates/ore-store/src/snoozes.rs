//! Snoozed mail on disk: one `snooze` row for each message snoozed, saying when it comes back. It
//! goes with its message.

use ore_core::{Changes, MessageId, Timestamp};
use rusqlite::{Connection, Transaction};

use crate::codec::{id, key, micros, timestamp};
use crate::rows::{put, remove};
use crate::{Error, rows};

pub(crate) fn save(tx: &Transaction<'_>, changes: &Changes) -> Result<(), Error> {
    for message in changes.messages() {
        let id = key(message.id.0)?;
        match changes.snoozed(message.id) {
            Some(until) => put(tx, "snooze", &[("message", &id)], &[("until", &micros(until))])?,
            None => remove(tx, "snooze", &[("message", &id)])?,
        }
    }
    Ok(())
}

/// When each snoozed message comes back, by message.
pub(crate) fn load(connection: &Connection) -> Result<Vec<(MessageId, Timestamp)>, Error> {
    rows::read(connection, "SELECT message, until FROM snooze ORDER BY message", |row| {
        Ok((MessageId(id(row.get(0)?)?), timestamp(row.get(1)?)?))
    })
}

#[cfg(test)]
mod tests;
