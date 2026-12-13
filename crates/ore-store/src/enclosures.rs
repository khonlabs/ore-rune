//! What answers enclose ([`Enclosure`]), kept with the drafts written here and the messages in the
//! outbox: one column of the draft's or the message's row for what introduces the original and
//! what it says, and a row for each picture its HTML shows. An enclosure never changes in a draft's
//! life, so its pictures are written once, with its first save.

use std::sync::Arc;

use ore_core::{Enclosed, Enclosure, InlineImage};
use rusqlite::{Connection, Transaction, params};

use crate::Error;
use crate::codec::{items, key, list};

/// Where the pictures of an enclosure are kept: beside drafts, or beside the outbox.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Pictures {
    Draft,
    Outbox,
}

impl Pictures {
    fn table(self) -> &'static str {
        match self {
            Self::Draft => "draft_image",
            Self::Outbox => "outbox_image",
        }
    }
}

/// `enclosure` in its column, without its pictures: its kind, what introduces it, what it says
/// and, when it has one, its HTML, as a list ([`list`]).
pub(crate) fn column(enclosure: Option<&Enclosure>) -> Option<String> {
    let enclosure = enclosure?;
    let kind = match enclosure.kind {
        Enclosed::Forward => "forward",
        Enclosed::Quote => "quote",
    };
    let mut fields = vec![kind.to_owned(), enclosure.head.clone(), enclosure.said.clone()];
    fields.extend(enclosure.html.clone());
    Some(list(&fields))
}

/// The enclosure [`column`] wrote, its pictures still to come.
pub(crate) fn read(column: Option<String>) -> Result<Option<Enclosure>, Error> {
    let Some(column) = column else { return Ok(None) };
    let mut fields = items(&column)?.into_iter();
    let (Some(kind), Some(head), Some(said)) = (fields.next(), fields.next(), fields.next()) else {
        return Err(Error::Corrupt("an enclosed message cut short".to_owned()));
    };
    let kind = match kind.as_str() {
        "forward" => Enclosed::Forward,
        "quote" => Enclosed::Quote,
        other => return Err(Error::Corrupt(format!("a message enclosed as “{other}”"))),
    };
    let html = fields.next();
    if fields.next().is_some() {
        return Err(Error::Corrupt("an enclosed message with more than it holds".to_owned()));
    }
    Ok(Some(Enclosure { kind, head, said, html, images: Vec::new() }))
}

/// Keeps the pictures of `enclosure`, held by the row `holder` of `pictures`' table: once, the
/// first time; none at all once it holds none.
pub(crate) fn save_pictures(
    tx: &Transaction<'_>,
    pictures: Pictures,
    holder: i64,
    enclosure: Option<&Enclosure>,
) -> Result<(), Error> {
    let table = pictures.table();
    let images = enclosure.map_or(&[][..], |enclosure| &enclosure.images[..]);
    if images.is_empty() {
        tx.prepare_cached(&format!("DELETE FROM {table} WHERE message = ?1"))?.execute([holder])?;
        return Ok(());
    }
    let kept: bool = tx
        .prepare_cached(&format!("SELECT EXISTS (SELECT 1 FROM {table} WHERE message = ?1)"))?
        .query_row([holder], |row| row.get(0))?;
    if kept {
        return Ok(());
    }
    let mut insert = tx.prepare_cached(&format!(
        "INSERT INTO {table} (message, position, content_id, mime_type, data) VALUES (?1, ?2, ?3, ?4, ?5)"
    ))?;
    for (position, image) in images.iter().enumerate() {
        insert.execute(params![holder, key(position as u64)?, image.content_id, image.mime_type, &image.data[..]])?;
    }
    Ok(())
}

/// Every picture in `pictures`' table, by the row holding it, in order.
pub(crate) fn load_pictures(connection: &Connection, pictures: Pictures) -> Result<Vec<(i64, InlineImage)>, Error> {
    let table = pictures.table();
    let mut statement = connection
        .prepare(&format!("SELECT message, content_id, mime_type, data FROM {table} ORDER BY message, position"))?;
    let mut rows = statement.query([])?;
    let mut loaded = Vec::new();
    while let Some(row) = rows.next()? {
        let data: Vec<u8> = row.get(3)?;
        let image = InlineImage { content_id: row.get(1)?, mime_type: row.get(2)?, data: Arc::from(data) };
        loaded.push((row.get(0)?, image));
    }
    Ok(loaded)
}

#[cfg(test)]
mod tests;
