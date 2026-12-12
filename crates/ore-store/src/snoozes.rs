//! Snoozed mail on disk: one `snooze` row for each message snoozed, saying when it comes back. It
//! goes with its message.

use ore_core::{Changes, MessageId, Timestamp};
use rusqlite::{Connection, Transaction, params};

use crate::Error;
use crate::codec::{id, key, micros, timestamp};

pub(crate) fn save(tx: &Transaction<'_>, changes: &Changes) -> Result<(), Error> {
    for message in changes.messages() {
        let id = key(message.id.0)?;
        match changes.snoozed(message.id) {
            Some(until) => tx
                .prepare_cached(
                    "INSERT INTO snooze (message, until) VALUES (?1, ?2) ON CONFLICT (message) DO UPDATE SET until = ?2",
                )?
                .execute(params![id, micros(until)])?,
            None => tx.prepare_cached("DELETE FROM snooze WHERE message = ?1")?.execute([id])?,
        };
    }
    Ok(())
}

/// When each snoozed message comes back, by message.
pub(crate) fn load(connection: &Connection) -> Result<Vec<(MessageId, Timestamp)>, Error> {
    let mut snoozes = Vec::new();
    let mut statement = connection.prepare("SELECT message, until FROM snooze ORDER BY message")?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        snoozes.push((MessageId(id(row.get(0)?)?), timestamp(row.get(1)?)?));
    }
    Ok(snoozes)
}

#[cfg(test)]
mod tests;
