//! Muted conversations on disk: one `mute` row for each message muted with its conversation. It
//! goes with its message.

use ore_core::{Changes, MessageId};
use rusqlite::{Connection, Transaction};

use crate::codec::{id, key};
use crate::rows::{put, remove};
use crate::{Error, rows};

pub(crate) fn save(tx: &Transaction<'_>, changes: &Changes) -> Result<(), Error> {
    for message in changes.messages() {
        let id = key(message.id.0)?;
        if changes.muted(message.id) {
            put(tx, "mute", &[("message", &id)], &[])?;
        } else {
            remove(tx, "mute", &[("message", &id)])?;
        }
    }
    Ok(())
}

/// The messages muted with their conversations.
pub(crate) fn load(connection: &Connection) -> Result<Vec<MessageId>, Error> {
    rows::read(connection, "SELECT message FROM mute ORDER BY message", |row| Ok(MessageId(id(row.get(0)?)?)))
}

#[cfg(test)]
mod tests;
