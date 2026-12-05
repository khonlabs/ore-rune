//! Finding words in bodies. Each message's search text, its body's plain text or its preview
//! until the body comes, is held in two full-text indexes as ore-core's [`IndexText`] puts it,
//! and each needle is looked up as its [`Lookup`] says: where that only narrows the texts down,
//! each is read and checked. So the database finds just what `BodyTexts` would, in memory.

use std::collections::HashSet;

use ore_core::MessageId;
use ore_core::search::{BodyHits, IndexText, Lookup, Needle};
use rusqlite::{Connection, OptionalExtension, params};

use crate::Error;
use crate::codec::{id, key};

/// The fewest characters the index of Thai by every three can look up; shorter Thai is read for
/// in the Thai it keeps.
const TRIGRAM: usize = 3;

const IN_WORDS: &str = "SELECT rowid FROM search_words WHERE search_words MATCH ?1";
const IN_THAI: &str = "SELECT rowid FROM search_thai WHERE search_thai MATCH ?1";
const READ_IN_THAI: &str = "SELECT rowid FROM search_thai WHERE instr(thai, ?1) > 0";
const TEXT: &str = "SELECT COALESCE(b.plain, m.preview) FROM message m LEFT JOIN body b ON b.message = m.id
                    WHERE m.id = ?1";
const EVERY_TEXT: &str =
    "SELECT m.id, COALESCE(b.plain, m.preview) FROM message m LEFT JOIN body b ON b.message = m.id";

/// Takes `text` as what search reads of `message`, in place of what it read before.
pub(crate) fn index(connection: &Connection, message: i64, text: &str) -> Result<(), Error> {
    unindex(connection, message)?;
    let indexed = IndexText::of(text);
    connection
        .prepare_cached("INSERT INTO search_words (rowid, words) VALUES (?1, ?2)")?
        .execute(params![message, indexed.words])?;
    if !indexed.thai.is_empty() {
        connection
            .prepare_cached("INSERT INTO search_thai (rowid, thai) VALUES (?1, ?2)")?
            .execute(params![message, indexed.thai])?;
    }
    Ok(())
}

/// Takes `message` out of the indexes: it is gone.
pub(crate) fn unindex(connection: &Connection, message: i64) -> Result<(), Error> {
    connection.prepare_cached("DELETE FROM search_words WHERE rowid = ?1")?.execute([message])?;
    connection.prepare_cached("DELETE FROM search_thai WHERE rowid = ?1")?.execute([message])?;
    Ok(())
}

/// Indexes every message's search text: for mail written before the indexes were.
pub(crate) fn index_all(connection: &Connection) -> Result<(), Error> {
    let mut every = connection.prepare(EVERY_TEXT)?;
    let mut rows = every.query([])?;
    while let Some(row) = rows.next()? {
        index(connection, row.get(0)?, &row.get::<_, String>(1)?)?;
    }
    Ok(())
}

/// What search reads of `message`: its body's plain text, or its preview while it has none.
/// `None` for a message there is no record of.
pub(crate) fn text(connection: &Connection, message: MessageId) -> Result<Option<String>, Error> {
    Ok(connection.prepare_cached(TEXT)?.query_row([key(message.0)?], |row| row.get(0)).optional()?)
}

/// The messages whose search text holds each of `needles`.
pub(crate) fn find<'a>(
    connection: &Connection,
    needles: impl IntoIterator<Item = &'a Needle>,
) -> Result<BodyHits, Error> {
    let mut hits = BodyHits::default();
    for needle in needles {
        hits.insert(needle.clone(), holding(connection, needle)?);
    }
    Ok(hits)
}

fn holding(connection: &Connection, needle: &Needle) -> Result<HashSet<MessageId>, Error> {
    match needle.lookup() {
        Lookup::Word { word, whole } => found(connection, IN_WORDS, &phrase(&[word], !whole)),
        Lookup::Thai(thai) => holding_thai(connection, thai),
        Lookup::Words(words) if words.is_empty() => checked(connection, None, needle),
        Lookup::Words(words) => {
            let narrowed = found(connection, IN_WORDS, &phrase(&words, true))?;
            checked(connection, Some(narrowed), needle)
        }
        Lookup::ThaiRuns(runs) => {
            let mut narrowed: Option<HashSet<MessageId>> = None;
            for run in runs {
                let holds = holding_thai(connection, run)?;
                narrowed = Some(match narrowed {
                    Some(narrowed) => narrowed.intersection(&holds).copied().collect(),
                    None => holds,
                });
            }
            checked(connection, narrowed, needle)
        }
    }
}

/// The messages whose Thai holds `thai`.
fn holding_thai(connection: &Connection, thai: &str) -> Result<HashSet<MessageId>, Error> {
    if thai.chars().count() >= TRIGRAM {
        found(connection, IN_THAI, &phrase(&[thai], false))
    } else {
        found(connection, READ_IN_THAI, thai)
    }
}

/// Of the messages `narrowed` to, every message when `None`, those whose search text holds
/// `needle`, each read and checked.
fn checked(
    connection: &Connection,
    narrowed: Option<HashSet<MessageId>>,
    needle: &Needle,
) -> Result<HashSet<MessageId>, Error> {
    let mut holding = HashSet::new();
    match narrowed {
        Some(narrowed) => {
            let mut text = connection.prepare_cached(TEXT)?;
            for message in narrowed {
                let mut rows = text.query([key(message.0)?])?;
                if let Some(row) = rows.next()?
                    && needle.is_in(&row.get::<_, String>(0)?)
                {
                    holding.insert(message);
                }
            }
        }
        None => {
            let mut every = connection.prepare_cached(EVERY_TEXT)?;
            let mut rows = every.query([])?;
            while let Some(row) = rows.next()? {
                if needle.is_in(&row.get::<_, String>(1)?) {
                    holding.insert(MessageId(id(row.get(0)?)?));
                }
            }
        }
    }
    Ok(holding)
}

/// The messages a query of `sql` on `parameter` gives the rowids of.
fn found(connection: &Connection, sql: &str, parameter: &str) -> Result<HashSet<MessageId>, Error> {
    let mut query = connection.prepare_cached(sql)?;
    let mut rows = query.query([parameter])?;
    let mut messages = HashSet::new();
    while let Some(row) = rows.next()? {
        messages.insert(MessageId(id(row.get(0)?)?));
    }
    Ok(messages)
}

/// `words` as a full-text query for them one after another, the last whole or, when `prefix`,
/// the start of a word.
fn phrase(words: &[&str], prefix: bool) -> String {
    let quoted = format!("\"{}\"", words.join(" ").replace('"', "\"\""));
    if prefix { quoted + " *" } else { quoted }
}

#[cfg(test)]
mod tests;
