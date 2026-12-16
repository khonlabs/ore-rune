//! The person's notes ([`ore_core::Note`]), kept beside the mail. They are the person's own work,
//! of no account's: removing one leaves them.

use ore_core::{Note, NoteChange, NoteId};
use rusqlite::{Connection, Transaction, params};

use crate::Error;
use crate::codec::{id, key, micros, timestamp};

/// Every note kept, in the order of their numbers.
pub(crate) fn load(connection: &Connection) -> Result<Vec<Note>, Error> {
    let mut notes = connection.prepare("SELECT id, text, changed FROM note ORDER BY id")?;
    let mut rows = notes.query([])?;
    let mut kept = Vec::new();
    while let Some(row) = rows.next()? {
        kept.push(Note { id: NoteId(id(row.get(0)?)?), text: row.get(1)?, changed: timestamp(row.get(2)?)? });
    }
    Ok(kept)
}

/// Writes what became of the notes: each kept in place of what was under its number, or forgotten.
pub(crate) fn save(tx: &Transaction<'_>, changes: &[NoteChange]) -> Result<(), Error> {
    for change in changes {
        match change {
            NoteChange::Keep(note) => {
                tx.prepare_cached(
                    "INSERT INTO note (id, text, changed) VALUES (?1, ?2, ?3)
                     ON CONFLICT (id) DO UPDATE SET text = ?2, changed = ?3",
                )?
                .execute(params![key(note.id.0)?, note.text, micros(note.changed)])?;
            }
            NoteChange::Forget(note) => {
                tx.prepare_cached("DELETE FROM note WHERE id = ?1")?.execute([key(note.0)?])?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
