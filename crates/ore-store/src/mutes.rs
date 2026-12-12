//! Muted conversations on disk: one `mute` row for each message muted with its conversation. It
//! goes with its message.

use ore_core::{Changes, MessageId};
use rusqlite::{Connection, Transaction};

use crate::Error;
use crate::codec::{id, key};

pub(crate) fn save(tx: &Transaction<'_>, changes: &Changes) -> Result<(), Error> {
    for message in changes.messages() {
        let id = key(message.id.0)?;
        let statement = if changes.muted(message.id) {
            "INSERT INTO mute (message) VALUES (?1) ON CONFLICT (message) DO NOTHING"
        } else {
            "DELETE FROM mute WHERE message = ?1"
        };
        tx.prepare_cached(statement)?.execute([id])?;
    }
    Ok(())
}

/// The messages muted with their conversations.
pub(crate) fn load(connection: &Connection) -> Result<Vec<MessageId>, Error> {
    let mut mutes = Vec::new();
    let mut statement = connection.prepare("SELECT message FROM mute ORDER BY message")?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        mutes.push(MessageId(id(row.get(0)?)?));
    }
    Ok(mutes)
}

#[cfg(test)]
mod tests;
