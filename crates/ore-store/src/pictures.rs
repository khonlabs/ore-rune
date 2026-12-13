//! The pictures the person set in a draft's text ([`Draft::pictures`]), kept with the drafts
//! written here and the messages in the outbox, a row each by Content-ID. A picture never changes
//! under its id, so a save writes only those new since the last and takes away those gone.

use std::sync::Arc;

use ore_core::{Draft, InlineImage};
use rusqlite::{Connection, Transaction, params};

use crate::Error;
use crate::codec::key;

/// Where a draft's pictures are kept: beside drafts, or beside the outbox.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Holder {
    Draft,
    Outbox,
}

impl Holder {
    fn table(self) -> &'static str {
        match self {
            Self::Draft => "draft_picture",
            Self::Outbox => "outbox_picture",
        }
    }
}

/// Keeps `draft`'s pictures, held by the row `holder` of `kept`'s table: those it holds now, in
/// its order, and no others.
pub(crate) fn save(tx: &Transaction<'_>, kept: Holder, holder: i64, draft: &Draft) -> Result<(), Error> {
    let table = kept.table();
    let mut held: Vec<String> = Vec::new();
    {
        let mut statement = tx.prepare_cached(&format!("SELECT content_id FROM {table} WHERE message = ?1"))?;
        let mut rows = statement.query([holder])?;
        while let Some(row) = rows.next()? {
            held.push(row.get(0)?);
        }
    }
    let mut gone = tx.prepare_cached(&format!("DELETE FROM {table} WHERE message = ?1 AND content_id = ?2"))?;
    for id in held.iter().filter(|id| !draft.pictures.iter().any(|picture| &picture.content_id == *id)) {
        gone.execute(params![holder, id])?;
    }
    let mut placed =
        tx.prepare_cached(&format!("UPDATE {table} SET position = ?3 WHERE message = ?1 AND content_id = ?2"))?;
    let mut new = tx.prepare_cached(&format!(
        "INSERT INTO {table} (message, content_id, position, mime_type, data) VALUES (?1, ?2, ?3, ?4, ?5)"
    ))?;
    for (position, picture) in draft.pictures.iter().enumerate() {
        let position = key(position as u64)?;
        if held.contains(&picture.content_id) {
            placed.execute(params![holder, picture.content_id, position])?;
        } else {
            new.execute(params![holder, picture.content_id, position, picture.mime_type, &picture.data[..]])?;
        }
    }
    Ok(())
}

/// Every picture in `kept`'s table, by the row holding it, in order.
pub(crate) fn load(connection: &Connection, kept: Holder) -> Result<Vec<(i64, InlineImage)>, Error> {
    let table = kept.table();
    let mut statement = connection
        .prepare(&format!("SELECT message, content_id, mime_type, data FROM {table} ORDER BY message, position"))?;
    let mut rows = statement.query([])?;
    let mut loaded = Vec::new();
    while let Some(row) = rows.next()? {
        let data: Vec<u8> = row.get(3)?;
        loaded.push((
            row.get(0)?,
            InlineImage { content_id: row.get(1)?, mime_type: row.get(2)?, data: Arc::from(data) },
        ));
    }
    Ok(loaded)
}
