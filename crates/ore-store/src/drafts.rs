//! What the person wrote ([`Draft`]), kept the same way beside the message a draft is filed as and in
//! the outbox: columns of a row for what it says, and rows of their own for its pictures. Its files are
//! the filed message's own, or the outbox's.

use std::sync::Arc;

use ore_core::{AccountId, Draft, DraftId, InlineImage, OutgoingAttachment, Signature};
use rusqlite::types::ValueRef;
use rusqlite::{Connection, Row, Transaction, params};

use crate::codec::{id, items, list};
use crate::load::{place, places};
use crate::rows::{self, Cell, put, put_list, remove};
use crate::{Error, enclosures, formattings, left_out};

/// Whose drafts: those filed in Drafts, or those sent and not yet gone.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Holder {
    Drafts,
    Outbox,
}

/// The columns of either's row that say what its draft does, in the order [`draft`] reads them.
const SAID: &str = "sender, recipients_to, recipients_cc, recipients_bcc, subject, text, in_reply_to, refs, signature,
    signature_after, enclosure, formatting, left_out, maybe_sent_as";

impl Holder {
    /// Its table, and the column that names a row of it.
    fn table(self) -> (&'static str, &'static str) {
        match self {
            Self::Drafts => ("draft", "message"),
            Self::Outbox => ("outbox", "id"),
        }
    }

    /// The table of the pictures that the original a draft encloses shows in its HTML.
    fn enclosed(self) -> &'static str {
        match self {
            Self::Drafts => "draft_image",
            Self::Outbox => "outbox_image",
        }
    }

    /// The table of the pictures the person set in the text.
    fn set(self) -> &'static str {
        match self {
            Self::Drafts => "draft_picture",
            Self::Outbox => "outbox_picture",
        }
    }

    /// What finds each draft: the row holding it, its account, its id and what it says.
    fn drafts(self) -> String {
        match self {
            Self::Drafts => format!(
                "SELECT message, (SELECT account FROM message WHERE id = draft.message), id, {SAID}
                 FROM draft ORDER BY message"
            ),
            Self::Outbox => format!("SELECT id, account, draft, {SAID} FROM outbox ORDER BY id"),
        }
    }

    /// What finds each file: the row holding its draft, its name, its kind and its bytes.
    fn files(self) -> &'static str {
        match self {
            Self::Drafts => {
                "SELECT a.message, coalesce(a.given_name, a.name), a.mime_type, f.data
                 FROM attachment a JOIN draft d ON d.message = a.message
                     LEFT JOIN file f ON f.message = a.message AND f.part = a.part
                 ORDER BY a.message, a.position"
            }
            Self::Outbox => "SELECT message, name, mime_type, data FROM outbox_file ORDER BY message, position",
        }
    }
}

/// Writes what `draft` says into the row of `holder`'s table that `key` names, with `rest`, what else
/// that row holds, and its pictures beside it.
pub(crate) fn save(
    tx: &Transaction<'_>,
    holder: Holder,
    key: i64,
    draft: &Draft,
    rest: &[Cell<'_>],
) -> Result<(), Error> {
    let (table, named) = holder.table();
    let refs = list(&draft.references);
    let (block, after) = draft.signature.as_ref().map(|signature| (&signature.block, signature.after as i64)).unzip();
    let enclosure = enclosures::column(draft.enclosure.as_ref());
    let formatting = formattings::column(&draft.formatting);
    let left_out = left_out::column(&draft.left_out);
    let maybe_sent_as = list(&draft.maybe_sent_as);
    let said: [Cell<'_>; 14] = [
        ("sender", &draft.from),
        ("recipients_to", &draft.to),
        ("recipients_cc", &draft.cc),
        ("recipients_bcc", &draft.bcc),
        ("subject", &draft.subject),
        ("text", &draft.text),
        ("in_reply_to", &draft.in_reply_to),
        ("refs", &refs),
        ("signature", &block),
        ("signature_after", &after),
        ("enclosure", &enclosure),
        ("formatting", &formatting),
        ("left_out", &left_out),
        ("maybe_sent_as", &maybe_sent_as),
    ];
    put(tx, table, &[(named, &key)], &[&said, rest].concat())?;
    save_enclosed(tx, holder.enclosed(), key, draft)?;
    save_set(tx, holder.set(), key, draft)
}

/// Every draft in `holder`'s table, by the key of its row, with its pictures and its files' bytes: they are
/// few, and each is ready to send as it stands. A file whose bytes an earlier Ore lost, the draft's account
/// having been removed as it moved to another, is left out: all the mail there is isn't refused for one
/// file of one draft.
pub(crate) fn load(connection: &Connection, holder: Holder) -> Result<Vec<(i64, Draft)>, Error> {
    let mut drafts = rows::read(connection, &holder.drafts(), |row| Ok((row.get(0)?, draft(row)?)))?;
    let places = places(drafts.iter().map(|(key, _)| *key));
    rows::each(connection, holder.files(), |row| {
        let place = place(&places, row.get(0)?, "a file")?;
        if let Some(data) = row.get::<_, Option<Vec<u8>>>(3)? {
            let file = OutgoingAttachment { name: row.get(1)?, mime_type: row.get(2)?, data: Arc::from(data) };
            drafts[place].1.files.push(file);
        }
        Ok(())
    })?;
    rows::each(connection, &pictures(holder.enclosed()), |row| {
        let place = place(&places, row.get(0)?, "a picture enclosed")?;
        if let Some(enclosure) = &mut drafts[place].1.enclosure {
            enclosure.images.push(picture(row)?);
        }
        Ok(())
    })?;
    rows::each(connection, &pictures(holder.set()), |row| {
        let place = place(&places, row.get(0)?, "a picture set")?;
        drafts[place].1.pictures.push(picture(row)?);
        Ok(())
    })?;
    Ok(drafts)
}

/// What a row found by [`Holder::drafts`] says, its files and pictures still to come.
fn draft(row: &Row<'_>) -> Result<Draft, Error> {
    // None in one taken up from elsewhere.
    let signature = match (row.get(11)?, row.get::<_, Option<i64>>(12)?) {
        (Some(block), Some(after)) => {
            let after = usize::try_from(after).map_err(|_| Error::Corrupt(format!("a signature {after} bytes up")))?;
            Some(Signature { block, after })
        }
        _ => None,
    };
    Ok(Draft {
        account: AccountId(id(row.get(1)?)?),
        id: DraftId::new(row.get::<_, String>(2)?),
        from: row.get(3)?,
        to: row.get(4)?,
        cc: row.get(5)?,
        bcc: row.get(6)?,
        subject: row.get(7)?,
        text: row.get(8)?,
        in_reply_to: row.get(9)?,
        references: items(rows::text(row, 10)?)?,
        signature,
        enclosure: enclosures::read(row.get(13)?)?,
        formatting: formattings::read(row.get(14)?)?,
        pictures: Vec::new(),
        files: Vec::new(),
        left_out: left_out::read(row.get(15)?)?,
        maybe_sent_as: items(rows::text(row, 16)?)?,
    })
}

/// Keeps in `table` the pictures of the original that `draft` encloses, held by the row `key`. An
/// enclosure never changes in a draft's life, so they are written once, with its first save, and all taken
/// away once it encloses none.
fn save_enclosed(tx: &Transaction<'_>, table: &'static str, key: i64, draft: &Draft) -> Result<(), Error> {
    let images = draft.enclosure.as_ref().map_or(&[][..], |enclosure| &enclosure.images);
    if images.is_empty() {
        return remove(tx, table, &[("message", &key)]);
    }
    if !tx.prepare_cached(&format!("SELECT 1 FROM {table} WHERE message = ?"))?.exists([key])? {
        put_pictures(tx, table, key, images)?;
    }
    Ok(())
}

/// Has `table` hold `pictures`, a list inside the record `key`, and no others.
pub(crate) fn put_pictures(
    tx: &Transaction<'_>,
    table: &'static str,
    key: i64,
    pictures: &[InlineImage],
) -> Result<(), Error> {
    let list: Vec<_> = pictures
        .iter()
        .enumerate()
        .map(|(position, picture)| {
            [
                ValueRef::Integer(position as i64),
                picture.content_id.as_str().into(),
                picture.mime_type.as_str().into(),
                picture.data[..].into(),
            ]
        })
        .collect();
    put_list(tx, table, ("message", key), ["position", "content_id", "mime_type", "data"], &list)?;
    Ok(())
}

/// Keeps in `table` the pictures the person set in `draft`'s text, held by the row `key`: those it holds
/// now, in its order, and no others. A picture never changes under its Content-ID, so only those new since
/// the last save are written.
fn save_set(tx: &Transaction<'_>, table: &'static str, key: i64, draft: &Draft) -> Result<(), Error> {
    let held: Vec<String> = tx
        .prepare_cached(&format!("SELECT content_id FROM {table} WHERE message = ?"))?
        .query_map([key], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    for gone in held.iter().filter(|id| !draft.pictures.iter().any(|picture| picture.content_id == **id)) {
        remove(tx, table, &[("message", &key), ("content_id", gone)])?;
    }
    let mut placed = tx.prepare_cached(&format!(
        "UPDATE {table} SET position = ?3 WHERE message = ?1 AND content_id = ?2 AND position <> ?3"
    ))?;
    for (position, picture) in draft.pictures.iter().enumerate() {
        let position = position as i64;
        if held.contains(&picture.content_id) {
            placed.execute(params![key, picture.content_id, position])?;
        } else {
            let named: [Cell<'_>; 2] = [("message", &key), ("content_id", &picture.content_id)];
            put(
                tx,
                table,
                &named,
                &[("position", &position), ("mime_type", &picture.mime_type), ("data", &&picture.data[..])],
            )?;
        }
    }
    Ok(())
}

/// The pictures that `table` holds of the record `key`, in order.
pub(crate) fn pictures_of(connection: &Connection, table: &str, key: i64) -> Result<Vec<InlineImage>, Error> {
    let select =
        format!("SELECT message, content_id, mime_type, data FROM {table} WHERE message = ? ORDER BY position");
    connection.prepare_cached(&select)?.query_and_then([key], picture)?.collect()
}

/// What finds each picture in `table`: the record holding it, its Content-ID, its kind and its bytes.
fn pictures(table: &str) -> String {
    format!("SELECT message, content_id, mime_type, data FROM {table} ORDER BY message, position")
}

/// The picture in a row that [`pictures`] found.
fn picture(row: &Row<'_>) -> Result<InlineImage, Error> {
    Ok(InlineImage { content_id: row.get(1)?, mime_type: row.get(2)?, data: Arc::from(row.get::<_, Vec<u8>>(3)?) })
}
