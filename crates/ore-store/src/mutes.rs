//! Muted conversations on disk: one `mute` row for each message muted with its conversation. It
//! goes with its message.

use ore_core::MessageId;
use rusqlite::Connection;

use crate::codec::id;
use crate::rows::Record;
use crate::{Error, rows};

/// Whether the message is muted with its conversation.
pub(crate) fn save(record: &Record<'_, '_>, muted: bool) -> Result<(), Error> {
    if muted { record.put("mute", &[]) } else { record.remove("mute") }
}

/// The messages muted with their conversations.
pub(crate) fn load(connection: &Connection) -> Result<Vec<MessageId>, Error> {
    rows::read(connection, "SELECT message FROM mute ORDER BY message", |row| Ok(MessageId(id(row.get(0)?)?)))
}

#[cfg(test)]
mod tests;
