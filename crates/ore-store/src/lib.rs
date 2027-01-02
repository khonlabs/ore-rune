//! Ore's mail and calendars on disk: one SQLite database holding every account, mailbox, message
//! and body, the messages sent and not yet gone, and every calendar and event.
//!
//! The window works from the [`MailStore`](ore_core::MailStore) in memory. This keeps a copy of
//! it: [`Database::save`] writes the store's [`Changes`] as they are taken, [`Database::load`]
//! [restores](ore_core::MailStore::restore) it as Ore opens, and [`Database::body`] and
//! [`Database::write_file`] read one body or file when the person opens it, the parts the store
//! doesn't hold. [`Database::search_bodies`] finds words in bodies, for the store's search to ask, and
//! [`Database::search_text`] reads back the text it found them in.
//! Beside the mail it keeps what was learned of the logos of the domains people write from
//! ([`Database::logo`]), the person's chats with the assistant ([`Database::chats`], forgotten
//! with an account whose mail they read), and each account's calendars:
//! [`Database::save_calendars`] writes a [`CalendarStore`](ore_calendar::CalendarStore)'s changes
//! and [`Database::load_calendars`] reads back what it is loaded from.
//!
//! What is deleted is zeroed where it was in the file; after an account's removal,
//! [`Database::scrub`] clears what the file still kept of its mail elsewhere. Beside the mail it
//! lists the accounts whose secret the system's credential store may still keep, written with the
//! rest of the store's changes.
//!
//! One Ore at a time has a file open ([`Error::InUse`]).
//!
//! Every call does its work on the calling thread. A `Database` belongs to one thread at a time,
//! the app's disk thread, never the UI thread.

#![forbid(unsafe_code)]

mod aside;
mod calendar;
mod chats;
mod codec;
mod deeds;
mod drafts;
mod enclosures;
mod filters;
mod formattings;
mod holding;
mod json;
mod left_out;
mod load;
mod logos;
mod mutes;
mod outbox;
mod private;
mod requests;
mod rows;
mod save;
mod schema;
mod scrub;
mod search;
mod secrets;
mod snoozes;
mod sorted;

use std::fmt;
use std::io::{self, Write};
use std::iter;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use ore_ai::{ChatChange, KeptChat};
use ore_calendar::store::{CalendarChanges, SavedCalendars};
use ore_core::avatar::Kept;
use ore_core::search::{BodyHits, Needle};
use ore_core::{Body, Changes, MailStore, MessageId, StoreError};
use rusqlite::Connection;
use rusqlite::config::DbConfig;

pub use calendar::Unreadable;
use holding::Hold;

/// How long a write waits on another program holding the file (a backup, say) before it fails.
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// How many statements are kept ready to run again: more than there are, for each message a save writes
/// takes dozens.
const STATEMENTS: usize = 256;

/// The mail database: a file, or memory for a run that keeps nothing.
pub struct Database {
    connection: Connection,
    /// What keeps another Ore from the file, let go of once the connection has closed. None in memory.
    _hold: Option<Hold>,
}

impl Database {
    /// The database in the file at `path`, made with its folder if there is none, for the person
    /// alone to read, and brought up to this version of Ore. Another Ore that has it open is given a
    /// moment to close it.
    pub fn open(path: &Path) -> Result<Self, Error> {
        Self::open_within(path, holding::CLOSING)
    }

    /// [`Database::open`], another Ore that has it open given `patience` to close it.
    fn open_within(path: &Path, patience: Duration) -> Result<Self, Error> {
        private::make_room(path).map_err(|err| Error::Folder(err.to_string()))?;
        let hold = Hold::take(path, patience)?;
        let connection = Connection::open(path)?;
        // Readers never wait on a write, and a write is safe on disk without waiting for it at
        // every commit: a crash loses at most the last commits, never the file.
        connection.pragma_update(None, "journal_mode", "wal")?;
        connection.pragma_update(None, "synchronous", "normal")?;
        // Where the disk is waited for, it has what was written on it, not in a memory of its own,
        // as a Mac lets it answer.
        connection.pragma_update(None, "fullfsync", true)?;
        Self::ready(connection, Some(hold))
    }

    /// A database in memory, gone with it: for a run that must leave the person's mail alone.
    pub fn in_memory() -> Result<Self, Error> {
        Self::ready(Connection::open_in_memory()?, None)
    }

    fn ready(mut connection: Connection, hold: Option<Hold>) -> Result<Self, Error> {
        connection.pragma_update(None, "foreign_keys", true)?;
        // What is deleted is zeroed where it was, not left readable in the file until written
        // over: a removed account's mail is gone from this computer ([`Database::scrub`]).
        connection.pragma_update(None, "secure_delete", true)?;
        connection.busy_timeout(BUSY_TIMEOUT)?;
        connection.set_prepared_statement_cache_capacity(STATEMENTS);
        // Each is planned once, whatever values it is given: else SQLite makes it anew from its text each time
        // it is run again, for a plan that might suit the new ones better.
        connection.set_db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_QPSG, true)?;
        schema::migrate(&mut connection)?;
        Ok(Self { connection, _hold: hold })
    }

    /// Writes `changes`, all or none of them. The disk is waited for only where they have a message on its
    /// way out, or one that went: that lost to a power cut, a message the person sent would be a draft
    /// again, one its server was handed would go again as if it hadn't left, and one that went be in doubt.
    pub fn save(&mut self, changes: &Changes) -> Result<(), Error> {
        let is_sending = changes.queued().next().is_some() || changes.unqueued().next().is_some();
        let is_sending = is_sending || changes.sent_copies().next().is_some() || changes.leftovers().next().is_some();
        self.connection.pragma_update(None, "synchronous", if is_sending { "full" } else { "normal" })?;
        let tx = self.connection.transaction()?;
        save::changes(&tx, changes)?;
        tx.commit()?;
        Ok(())
    }

    /// Clears what the file still keeps of records deleted earlier: after an account's removal,
    /// so nothing of its mail can be read back from the file. Every delete zeroes what it deletes;
    /// this rebuilds search's indexes, which keep words of what was deleted from them, and empties
    /// the log of recent writes, which keeps pages as they were. Takes as long as rewriting the
    /// indexes does, so only for the rare removal: when [`Database::scrub_due`] says so.
    pub fn scrub(&mut self) -> Result<(), Error> {
        scrub::scrub(&self.connection)
    }

    /// Whether a scrub is owed: a save removed an account, and no scrub has finished since. The
    /// file keeps this, so a scrub that failed, or that a quit cut off, is owed when it next opens.
    pub fn scrub_due(&self) -> Result<bool, Error> {
        scrub::due(&self.connection)
    }

    /// Sets the database at `path` aside, for Ore to start over on a new file while the old one
    /// is kept: its files move into a new folder, `Backups/<name> <stamp>`, beside it, and that
    /// folder is given back; `None` when there was no database there. All of them move, or none.
    /// Nothing moves while it is open.
    pub fn set_aside(path: &Path, stamp: &str) -> Result<Option<PathBuf>, Error> {
        aside::set_aside(path, stamp)
    }

    /// The store that everything saved but bodies makes, all of it as one save left it.
    pub fn load(&self) -> Result<MailStore, Error> {
        let tx = self.connection.unchecked_transaction()?;
        let store = load::store(&tx)?;
        tx.finish()?;
        Ok(store)
    }

    /// `message`'s body, or `None` when none was saved.
    pub fn body(&self, message: MessageId) -> Result<Option<Body>, Error> {
        load::body(&self.connection, message)
    }

    /// Of `messages`, those with no body saved, in the order given.
    pub fn without_bodies(&self, messages: &[MessageId]) -> Result<Vec<MessageId>, Error> {
        load::without_bodies(&self.connection, messages)
    }

    /// Copies the bytes of `message`'s file `part` to `to`, a little at a time, so a large file
    /// is never held whole; `false` when none were saved.
    pub fn write_file(&self, message: MessageId, part: &str, to: &mut impl Write) -> Result<bool, Error> {
        let Some(mut file) = load::file(&self.connection, message, part)? else { return Ok(false) };
        io::copy(&mut file, to).map_err(Error::Output)?;
        Ok(true)
    }

    /// The bytes of `message`'s file `part`, read straight to where they are kept, so they are never held
    /// twice; `None` when none were saved.
    pub fn file(&self, message: MessageId, part: &str) -> Result<Option<Arc<[u8]>>, Error> {
        let Some(file) = load::file(&self.connection, message, part)? else { return Ok(None) };
        let mut bytes: Arc<[u8]> = iter::repeat_n(0, file.len()).collect();
        file.read_at_exact(Arc::make_mut(&mut bytes), 0)?;
        Ok(Some(bytes))
    }

    /// The messages whose body, or preview while none was saved, holds each of `needles`: the
    /// needles a search's [`Matcher`](ore_core::search::Matcher) looks for in bodies, found as
    /// [`BodyTexts`](ore_core::search::BodyTexts) would find them.
    pub fn search_bodies<'a>(&self, needles: impl IntoIterator<Item = &'a Needle>) -> Result<BodyHits, Error> {
        search::find(&self.connection, needles)
    }

    /// What search reads of `message`, its body's plain text or its preview while none was
    /// saved: for an [excerpt](ore_core::search::excerpt) of where a search found it. `None` for
    /// a message that isn't saved.
    pub fn search_text(&self, message: MessageId) -> Result<Option<String>, Error> {
        search::text(&self.connection, codec::key(message.0)?)
    }

    /// What an earlier run learned of `domain`'s logo; `None` when nothing was.
    pub fn logo(&self, domain: &str) -> Result<Option<Kept>, Error> {
        logos::recall(&self.connection, domain)
    }

    /// Keeps `kept` as what was learned of `domain`'s logo, in place of what was.
    pub fn keep_logo(&mut self, domain: &str, kept: &Kept) -> Result<(), Error> {
        logos::keep(&self.connection, domain, kept)
    }

    /// Forgets every logo, as when the person turns them off or removes an account.
    pub fn clear_logos(&mut self) -> Result<(), Error> {
        logos::clear(&self.connection)
    }

    /// Every chat with the assistant kept, in the order of their numbers. Read apart from the
    /// mail, so chats that can't be read keep no one from it.
    pub fn chats(&self) -> Result<Vec<KeptChat>, Error> {
        chats::load(&self.connection)
    }

    /// Writes what became of the chats with the assistant, all or none of it: each kept in place
    /// of what was under its number, or forgotten.
    pub fn save_chats(&mut self, changes: &[ChatChange]) -> Result<(), Error> {
        let tx = self.connection.transaction()?;
        chats::save(&tx, changes)?;
        tx.commit()?;
        Ok(())
    }

    /// Forgets every chat with the assistant, as when what was kept of them can't be read.
    pub fn clear_chats(&mut self) -> Result<(), Error> {
        chats::clear(&self.connection)
    }

    /// Writes a calendar store's `changes`, all or none of them.
    pub fn save_calendars(&mut self, changes: &CalendarChanges) -> Result<(), Error> {
        let tx = self.connection.transaction()?;
        calendar::save(&tx, changes)?;
        tx.commit()?;
        Ok(())
    }

    /// Every calendar kept, as a calendar store is [loaded](ore_calendar::CalendarStore::load)
    /// from. Read apart from the mail, so calendars that can't be read keep no one from it. What
    /// can't be read of them is let go of, here and in the file, for its service to be asked for it
    /// again, and told beside them.
    pub fn load_calendars(&mut self) -> Result<(SavedCalendars, Option<Unreadable>), Error> {
        let (saved, unreadable) = calendar::load(&self.connection)?;
        if unreadable.is_some() {
            // Should it stay in the file, what is read again is written over it, or the next run
            // lets go of it.
            self.replace_calendars(&saved).ok();
        }
        Ok((saved, unreadable))
    }

    fn replace_calendars(&mut self, saved: &SavedCalendars) -> Result<(), Error> {
        let tx = self.connection.transaction()?;
        calendar::replace(&tx, saved)?;
        tx.commit()?;
        Ok(())
    }

    /// Forgets every calendar and all that goes with them, for each to be read from its service
    /// again: as when what was kept of them can't be read. The mail stays.
    pub fn clear_calendars(&mut self) -> Result<(), Error> {
        let tx = self.connection.transaction()?;
        calendar::clear(&tx)?;
        tx.commit()?;
        Ok(())
    }
}

/// Why the database couldn't be opened, read or written.
#[derive(Debug)]
pub enum Error {
    /// The folder for the file couldn't be made.
    Folder(String),
    /// Another Ore has the file open.
    InUse,
    /// The system couldn't say whether another Ore has the file open.
    Hold(std::io::Error),
    /// SQLite refused: a disk full or failing, a file locked or damaged.
    Sqlite(rusqlite::Error),
    /// The file is from a newer Ore, at this schema version.
    Newer(i64),
    /// The file holds what no Ore writes.
    Corrupt(String),
    /// The file holds mail no store takes in.
    Refused(StoreError),
    /// The database couldn't be set aside: what went wrong, and what became of its files, in
    /// sentences.
    Move(String),
    /// A file couldn't be written out where it was asked.
    Output(std::io::Error),
}

impl From<rusqlite::Error> for Error {
    fn from(err: rusqlite::Error) -> Self {
        Self::Sqlite(err)
    }
}

impl From<StoreError> for Error {
    fn from(err: StoreError) -> Self {
        Self::Refused(err)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Folder(why) => write!(f, "couldn’t make the folder for the mail database: {why}"),
            Self::InUse => f.write_str("another Ore has the mail database open"),
            Self::Hold(err) => write!(f, "couldn’t keep the mail database for this Ore alone: {err}"),
            Self::Sqlite(err) => write!(f, "{err}"),
            Self::Newer(version) => write!(f, "the mail database is from a newer Ore (version {version})"),
            Self::Corrupt(what) => write!(f, "the mail database is damaged: {what}"),
            Self::Refused(err) => write!(f, "it holds mail that can’t be: {err}"),
            Self::Move(why) => f.write_str(why),
            Self::Output(err) => write!(f, "{err}"),
        }
    }
}

impl std::error::Error for Error {}

#[cfg(test)]
mod tests;
