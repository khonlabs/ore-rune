//! Finding words in bodies. Each message's search text, its body's plain text or its preview
//! until the body comes, is held in two full-text indexes as ore-core's [`IndexText`] puts it,
//! and each needle is looked up as its [`Lookup`] says: where that only narrows the texts down,
//! each is read and checked. So the database finds just what `BodyTexts` would, in memory.

use std::collections::{BTreeSet, HashSet};

use ore_core::MessageId;
use ore_core::search::{BodyHits, IndexText, Lookup, Needle};
use rusqlite::{Connection, OptionalExtension, params};

use crate::codec::{id, key};
use crate::{Error, rows};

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

/// Has search read each of `messages` anew, or no more where there is no record of it. It is for the end of
/// a save: before each statement that could be undone by itself, SQLite has an index write out what it
/// gathered, as a part of its own to be merged with the others later.
pub(crate) fn read_anew(connection: &Connection, messages: &BTreeSet<i64>) -> Result<(), Error> {
    for &message in messages {
        connection.prepare_cached("DELETE FROM search_words WHERE rowid = ?1")?.execute([message])?;
        connection.prepare_cached("DELETE FROM search_thai WHERE rowid = ?1")?.execute([message])?;
        if let Some(text) = text(connection, message)? {
            index(connection, message, &text)?;
        }
    }
    Ok(())
}

/// Takes `text` as what search reads of `message`, which it has read nothing of.
fn index(connection: &Connection, message: i64, text: &str) -> Result<(), Error> {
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

/// Indexes every message's search text: for mail written before the indexes were.
pub(crate) fn index_all(connection: &Connection) -> Result<(), Error> {
    rows::each(connection, EVERY_TEXT, |row| index(connection, row.get(0)?, rows::text(row, 1)?))
}

/// What search reads of `message`: its body's plain text, or its preview while it has none.
/// `None` for a message there is no record of.
pub(crate) fn text(connection: &Connection, message: i64) -> Result<Option<String>, Error> {
    Ok(connection.prepare_cached(TEXT)?.query_row([message], |row| row.get(0)).optional()?)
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

fn holding(connection: &Connection, needle: &Needle) -> Result<Vec<MessageId>, Error> {
    match needle.lookup() {
        Lookup::Word { word, whole } => found(connection, IN_WORDS, &phrase(&[word], !whole)),
        Lookup::Thai(thai) => holding_thai(connection, thai),
        Lookup::Words(words) if words.is_empty() => checked(connection, None, needle),
        Lookup::Words(words) => {
            let narrowed = found(connection, IN_WORDS, &phrase(&words, true))?;
            checked(connection, Some(narrowed), needle)
        }
        Lookup::ThaiRuns(runs) => {
            let mut narrowed: Option<Vec<MessageId>> = None;
            for run in runs {
                let mut holds = holding_thai(connection, run)?;
                if let Some(narrowed) = narrowed {
                    let narrowed: HashSet<MessageId> = narrowed.into_iter().collect();
                    holds.retain(|message| narrowed.contains(message));
                }
                narrowed = Some(holds);
            }
            checked(connection, narrowed, needle)
        }
    }
}

/// The messages whose Thai holds `thai`.
fn holding_thai(connection: &Connection, thai: &str) -> Result<Vec<MessageId>, Error> {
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
    narrowed: Option<Vec<MessageId>>,
    needle: &Needle,
) -> Result<Vec<MessageId>, Error> {
    let mut holding = Vec::new();
    match narrowed {
        Some(narrowed) => {
            for message in narrowed {
                if text(connection, key(message.0)?)?.is_some_and(|text| needle.is_in(&text)) {
                    holding.push(message);
                }
            }
        }
        None => rows::each(connection, EVERY_TEXT, |row| {
            if needle.is_in(rows::text(row, 1)?) {
                holding.push(MessageId(id(row.get(0)?)?));
            }
            Ok(())
        })?,
    }
    Ok(holding)
}

/// The messages a query of `sql` on `parameter` gives the rowids of.
fn found(connection: &Connection, sql: &str, parameter: &str) -> Result<Vec<MessageId>, Error> {
    connection.prepare_cached(sql)?.query_and_then([parameter], |row| Ok(MessageId(id(row.get(0)?)?)))?.collect()
}

/// `words` as a full-text query for them one after another, the last whole or, when `prefix`,
/// the start of a word.
fn phrase(words: &[&str], prefix: bool) -> String {
    let quoted = format!("\"{}\"", words.join(" ").replace('"', "\"\""));
    if prefix { quoted + " *" } else { quoted }
}

#[cfg(test)]
mod tests;
