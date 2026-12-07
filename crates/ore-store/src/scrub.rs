//! Clearing out of the files what deleted records leave readable in them, as removing an account
//! promises: its mail is gone from this computer. Every connection deletes with SQLite's
//! `secure_delete` on ([`crate::Database::open`]), so a row deleted is zeroed where it was, and so
//! is a page it freed (a long body's overflow, say). Two places keep more, which a scrub clears:
//! search's indexes, whose structure keeps words of what was deleted from them until it is
//! rebuilt, and the log of recent writes, which holds each page as it was before, until it is
//! emptied into the file.
//!
//! The file says when a scrub is owed: the save that removes an account records it, in the same
//! transaction, and only a scrub that finishes takes it back. One that fails, or that a quit or a
//! crash cuts off, is still owed the next time the file is opened.

use rusqlite::ffi::{self, SQLITE_BUSY};
use rusqlite::{Connection, Transaction};

use crate::Error;

/// Records, in `tx`, that a scrub is owed.
pub(crate) fn owe(tx: &Transaction<'_>) -> Result<(), Error> {
    tx.prepare_cached("INSERT INTO scrub_due (due) VALUES (1) ON CONFLICT DO NOTHING")?.execute([])?;
    Ok(())
}

/// Whether a scrub is owed.
pub(crate) fn due(connection: &Connection) -> Result<bool, Error> {
    Ok(connection.query_row("SELECT EXISTS (SELECT 1 FROM scrub_due)", [], |row| row.get(0))?)
}

/// Rebuilds search's indexes from the messages that stay, and empties the log into the file,
/// cutting it to nothing; then takes back that a scrub is owed. Takes as long as rewriting the
/// indexes does: for the rare removal.
pub(crate) fn scrub(connection: &Connection) -> Result<(), Error> {
    connection.execute_batch(
        "INSERT INTO search_words (search_words) VALUES ('optimize');
         INSERT INTO search_thai (search_thai) VALUES ('optimize');",
    )?;
    // Done when no other program (a backup, say) held the log open: else it is tried again.
    let busy: i64 = connection.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| row.get(0))?;
    if busy != 0 {
        let held = "another program is reading the mail database".to_owned();
        return Err(Error::Sqlite(rusqlite::Error::SqliteFailure(ffi::Error::new(SQLITE_BUSY), Some(held))));
    }
    // Written to the log after it was emptied: what it writes there is no one's mail.
    connection.execute("DELETE FROM scrub_due", [])?;
    Ok(())
}

#[cfg(test)]
mod tests;
