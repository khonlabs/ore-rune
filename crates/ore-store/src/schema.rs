//! The database's tables, and the steps that bring a file made by an older Ore up to them. A file
//! records how far it has come in SQLite's `user_version`; each step runs in the same transaction
//! as the record that it ran, so a file is always at one version or the next.

use rusqlite::Connection;

use crate::Error;

/// The steps, in order: step `n` takes a file from version `n` to `n + 1`.
const STEPS: &[&str] = &[V1];

/// Every account, mailbox, message and body. What only follows from these (conversations, each
/// mailbox's list) is worked out again on load and never stored, so it can't go stale.
const V1: &str = "
CREATE TABLE account (
    id INTEGER PRIMARY KEY,
    -- Its place in the sidebar, from the top.
    position INTEGER NOT NULL,
    provider TEXT NOT NULL,
    organization TEXT NOT NULL,
    email TEXT NOT NULL,
    display_name TEXT NOT NULL,
    nickname TEXT NOT NULL,
    signature TEXT NOT NULL
) STRICT;

CREATE TABLE alias (
    account INTEGER NOT NULL REFERENCES account (id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    email TEXT NOT NULL,
    name TEXT NOT NULL,
    reply_to TEXT NOT NULL,
    is_own INTEGER NOT NULL,
    PRIMARY KEY (account, position)
) STRICT, WITHOUT ROWID;

CREATE TABLE mailbox (
    id INTEGER PRIMARY KEY,
    account INTEGER NOT NULL REFERENCES account (id) ON DELETE CASCADE,
    role TEXT NOT NULL,
    name TEXT NOT NULL,
    -- Its parents' names and its own, as a list (codec::list).
    path TEXT NOT NULL
) STRICT;
CREATE INDEX mailbox_account ON mailbox (account);

CREATE TABLE message (
    id INTEGER PRIMARY KEY,
    account INTEGER NOT NULL REFERENCES account (id) ON DELETE CASCADE,
    subject TEXT NOT NULL,
    preview TEXT NOT NULL,
    -- Microseconds since the Unix epoch.
    received INTEGER NOT NULL,
    flags INTEGER NOT NULL,
    message_id TEXT,
    in_reply_to TEXT,
    -- The References header, as a list (codec::list).
    refs TEXT NOT NULL,
    thread_hint TEXT
) STRICT;
CREATE INDEX message_account ON message (account);

-- The mailboxes each message is filed in.
CREATE TABLE filed (
    message INTEGER NOT NULL REFERENCES message (id) ON DELETE CASCADE,
    mailbox INTEGER NOT NULL REFERENCES mailbox (id) ON DELETE CASCADE,
    PRIMARY KEY (message, mailbox)
) STRICT, WITHOUT ROWID;
CREATE INDEX filed_mailbox ON filed (mailbox);

-- Each address of a message, by field (codec::Field) and place in it.
CREATE TABLE address (
    message INTEGER NOT NULL REFERENCES message (id) ON DELETE CASCADE,
    field INTEGER NOT NULL,
    position INTEGER NOT NULL,
    name TEXT NOT NULL,
    email TEXT NOT NULL,
    PRIMARY KEY (message, field, position)
) STRICT, WITHOUT ROWID;
CREATE INDEX address_email ON address (email);

CREATE TABLE attachment (
    message INTEGER NOT NULL REFERENCES message (id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    part TEXT NOT NULL,
    name TEXT NOT NULL,
    mime_type TEXT NOT NULL,
    size INTEGER NOT NULL,
    content_id TEXT,
    inline INTEGER NOT NULL,
    PRIMARY KEY (message, position)
) STRICT, WITHOUT ROWID;

CREATE TABLE body (
    message INTEGER PRIMARY KEY REFERENCES message (id) ON DELETE CASCADE,
    text TEXT,
    html TEXT,
    plain TEXT NOT NULL
) STRICT;

-- The pictures a body's page shows from among the message's own parts.
CREATE TABLE inline_image (
    message INTEGER NOT NULL REFERENCES body (message) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    content_id TEXT NOT NULL,
    mime_type TEXT NOT NULL,
    data BLOB NOT NULL,
    PRIMARY KEY (message, position)
) STRICT, WITHOUT ROWID;
";

/// Brings the database up to the last step's version, refusing a file a newer Ore made: this one
/// would misread what it doesn't know.
pub(crate) fn migrate(connection: &mut Connection) -> Result<(), Error> {
    let tx = connection.transaction()?;
    let version: i64 = tx.pragma_query_value(None, "user_version", |row| row.get(0))?;
    let done = usize::try_from(version).map_err(|_| Error::Corrupt(format!("schema version {version}")))?;
    if done > STEPS.len() {
        return Err(Error::Newer(version));
    }
    for (step, sql) in STEPS.iter().enumerate().skip(done) {
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", step as i64 + 1)?;
    }
    tx.commit()?;
    Ok(())
}
