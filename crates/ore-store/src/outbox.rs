//! The outbox on disk: each message sent and not yet gone, as one `outbox` row and its files. What
//! a message says is written once, with it; after that only where it stands changes, and when it
//! is dated: a scheduled message is dated when it goes. Gone, it
//! leaves with its files, but for a message whose copy Ore is yet to file in its server's Sent:
//! the row stays, standing as that copy, until the copy is filed or given up. Taken back or thrown
//! away, it leaves at once.

use std::sync::Arc;

use ore_core::{
    AccountId, Changes, Draft, DraftId, MessageId, OutboxId, OutgoingAttachment, Phase, Queued, SentCopy, Stage, Stamp,
    Timestamp,
};
use rusqlite::{Connection, Row, Transaction, params};

use crate::Error;
use crate::codec::{id, items, key, list, micros, timestamp, unique, unique_hex};
use crate::enclosures::{self, Pictures};
use crate::formattings;
use crate::load::{place, places, signature};
use crate::pictures::{self, Holder};

pub(crate) fn save(tx: &Transaction<'_>, changes: &Changes) -> Result<(), Error> {
    for queued in changes.queued() {
        message(tx, queued.id, &queued.draft, queued.stamp, &Columns::of(&queued.phase))?;
    }
    for copy in changes.sent_copies() {
        message(tx, copy.id, &copy.draft, copy.stamp, &Columns::of_copy(copy)?)?;
    }
    for gone in changes.unqueued() {
        tx.prepare_cached("DELETE FROM outbox WHERE id = ?1")?.execute([key(gone.0)?])?;
    }
    Ok(())
}

/// What the outbox holds, as [`load`] reads it back: the messages on their way, and those gone
/// whose copy for Sent is yet to be filed, each oldest first.
pub(crate) struct Loaded {
    pub outbox: Vec<Queued>,
    pub sent_copies: Vec<SentCopy>,
}

/// Writes message `id`, `draft` stamped `stamp`, standing as `columns` say: the whole message the
/// first time, and after that where it stands and what it answers, which a server may name anew.
fn message(
    tx: &Transaction<'_>,
    id: OutboxId,
    draft: &Draft,
    stamp: Stamp,
    columns: &Columns<&str>,
) -> Result<(), Error> {
    let id = key(id.0)?;
    tx.prepare_cached(
        "INSERT INTO outbox (id, account, draft, sender, recipients_to, recipients_cc, recipients_bcc, subject, text,
             in_reply_to, refs, signature, signature_after, sent, stamp, stage, due, tries, error, maybe_sent,
             enclosure, formatting, filed_as)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22,
             ?23)
         ON CONFLICT (id) DO UPDATE SET in_reply_to = ?10, refs = ?11, sent = ?14, stage = ?16, due = ?17, tries = ?18,
             error = ?19, maybe_sent = ?20, filed_as = ?23",
    )?
    .execute(params![
        id,
        key(draft.account.0)?,
        draft.id.as_str(),
        draft.from,
        draft.to,
        draft.cc,
        draft.bcc,
        draft.subject,
        draft.text,
        draft.in_reply_to,
        list(&draft.references),
        draft.signature.as_ref().map(|signature| signature.block.as_str()),
        draft.signature.as_ref().map(|signature| key(signature.after as u64)).transpose()?,
        micros(stamp.date),
        unique_hex(stamp.unique),
        columns.tag,
        columns.due.map(micros),
        columns.tries,
        columns.error,
        columns.maybe_sent,
        enclosures::column(draft.enclosure.as_ref()),
        formattings::column(&draft.formatting),
        columns.filed_as,
    ])?;
    enclosures::save_pictures(tx, Pictures::Outbox, id, draft.enclosure.as_ref())?;
    pictures::save(tx, Holder::Outbox, id, draft)?;
    let mut file = tx.prepare_cached(
        "INSERT INTO outbox_file (message, position, name, mime_type, data) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (message, position) DO NOTHING",
    )?;
    for (position, attached) in draft.files.iter().enumerate() {
        file.execute(params![id, key(position as u64)?, attached.name, attached.mime_type, &attached.data[..]])?;
    }
    Ok(())
}

/// Each message in the outbox, oldest first, with its files' bytes: they are few, and each is
/// ready to go as it stands.
pub(crate) fn load(connection: &Connection) -> Result<Loaded, Error> {
    let mut rows = Vec::new();
    let mut statement = connection.prepare(
        "SELECT id, account, draft, sender, recipients_to, recipients_cc, recipients_bcc, subject, text, in_reply_to,
             refs, signature, signature_after, sent, stamp, stage, due, tries, error, maybe_sent, enclosure,
             formatting, filed_as
         FROM outbox ORDER BY id",
    )?;
    let mut query = statement.query([])?;
    while let Some(row) = query.next()? {
        rows.push(read(row)?);
    }
    let places = places(rows.iter().map(|(id, ..)| *id));

    let mut statement =
        connection.prepare("SELECT message, name, mime_type, data FROM outbox_file ORDER BY message, position")?;
    let mut query = statement.query([])?;
    while let Some(row) = query.next()? {
        let place = place(&places, OutboxId(id(row.get(0)?)?), "a file in the outbox")?;
        let data: Vec<u8> = row.get(3)?;
        let file = OutgoingAttachment { name: row.get(1)?, mime_type: row.get(2)?, data: Arc::from(data) };
        rows[place].1.files.push(file);
    }
    for (holder, image) in enclosures::load_pictures(connection, Pictures::Outbox)? {
        let place = place(&places, OutboxId(id(holder)?), "a picture in the outbox")?;
        if let Some(enclosure) = &mut rows[place].1.enclosure {
            enclosure.images.push(image);
        }
    }
    for (holder, picture) in pictures::load(connection, Holder::Outbox)? {
        let place = place(&places, OutboxId(id(holder)?), "a picture set in a message in the outbox")?;
        rows[place].1.pictures.push(picture);
    }

    let mut loaded = Loaded { outbox: Vec::new(), sent_copies: Vec::new() };
    for (id, draft, stamp, standing) in rows {
        match standing {
            Standing::Queued(phase) => loaded.outbox.push(Queued { id, draft, stamp, phase }),
            Standing::Copy { stage, filed_as } => {
                loaded.sent_copies.push(SentCopy { id, draft, stamp, filed_as, stage });
            }
        }
    }
    Ok(loaded)
}

/// One row: the message, without its files, and where it stands.
fn read(row: &Row<'_>) -> Result<(OutboxId, Draft, Stamp, Standing), Error> {
    let draft = Draft {
        id: DraftId::new(row.get::<_, String>(2)?),
        account: AccountId(id(row.get(1)?)?),
        from: row.get(3)?,
        to: row.get(4)?,
        cc: row.get(5)?,
        bcc: row.get(6)?,
        subject: row.get(7)?,
        text: row.get(8)?,
        formatting: formattings::read(row.get(21)?)?,
        pictures: Vec::new(),
        files: Vec::new(),
        in_reply_to: row.get(9)?,
        references: items(&row.get::<_, String>(10)?)?,
        signature: signature(row.get(11)?, row.get(12)?)?,
        enclosure: enclosures::read(row.get(20)?)?,
    };
    let stamp = Stamp { date: timestamp(row.get(13)?)?, unique: unique(&row.get::<_, String>(14)?)? };
    let tries = u32::try_from(row.get::<_, i64>(17)?).map_err(|_| Error::Corrupt("a count of tries".to_owned()))?;
    let columns = Columns {
        tag: row.get::<_, String>(15)?,
        due: row.get::<_, Option<i64>>(16)?.map(timestamp).transpose()?,
        tries,
        error: row.get(18)?,
        maybe_sent: row.get(19)?,
        filed_as: row.get(22)?,
    };
    Ok((OutboxId(id(row.get(0)?)?), draft, stamp, columns.standing()?))
}

/// Where a message of the outbox stands: on its way, or gone with its copy for Sent yet to be
/// filed on its server.
enum Standing {
    Queued(Phase),
    Copy { stage: Stage, filed_as: Option<MessageId> },
}

/// Where a message stands as its columns hold it: a tag, and what each place carries, the rest
/// left empty. A copy for Sent is due from `due`, or was asked for at `due`, and stands here
/// meanwhile as the message `filed_as`.
struct Columns<T> {
    tag: T,
    due: Option<Timestamp>,
    tries: u32,
    error: Option<String>,
    maybe_sent: bool,
    filed_as: Option<i64>,
}

impl Columns<&'static str> {
    const EMPTY: Self = Columns { tag: "", due: None, tries: 0, error: None, maybe_sent: false, filed_as: None };

    fn of(phase: &Phase) -> Self {
        match phase {
            Phase::Held { until } => Columns { tag: "held", due: Some(*until), ..Self::EMPTY },
            Phase::Scheduled { at } => Columns { tag: "scheduled", due: Some(*at), ..Self::EMPTY },
            Phase::Sending { tries, maybe_sent } => {
                Columns { tag: "sending", tries: *tries, maybe_sent: *maybe_sent, ..Self::EMPTY }
            }
            Phase::Retrying { at, tries, error, maybe_sent } => Columns {
                tag: "retrying",
                due: Some(*at),
                tries: *tries,
                error: Some(error.clone()),
                maybe_sent: *maybe_sent,
                ..Self::EMPTY
            },
            Phase::Unsent { tries, error, maybe_sent } => Columns {
                tag: "unsent",
                tries: *tries,
                error: Some(error.clone()),
                maybe_sent: *maybe_sent,
                ..Self::EMPTY
            },
        }
    }

    fn of_copy(copy: &SentCopy) -> Result<Self, Error> {
        let (tag, due, tries) = match copy.stage {
            Stage::Due { at, tries } => ("copy-due", at, tries),
            Stage::Asked { since, tries } => ("copy-asked", since, tries),
        };
        let filed_as = copy.filed_as.map(|message| key(message.0)).transpose()?;
        Ok(Columns { tag, due: Some(due), tries, filed_as, ..Self::EMPTY })
    }
}

impl Columns<String> {
    /// Where these columns say the message stands; a tag no Ore writes, or a place missing what it
    /// carries, is corrupt.
    fn standing(self) -> Result<Standing, Error> {
        let Columns { tag, due, tries, error, maybe_sent, filed_as } = self;
        let filed_as = filed_as.map(|message| id(message).map(MessageId)).transpose()?;
        Ok(match (tag.as_str(), due, error) {
            ("held", Some(until), None) => Standing::Queued(Phase::Held { until }),
            ("scheduled", Some(at), None) => Standing::Queued(Phase::Scheduled { at }),
            ("sending", None, None) => Standing::Queued(Phase::Sending { tries, maybe_sent }),
            ("retrying", Some(at), Some(error)) => Standing::Queued(Phase::Retrying { at, tries, error, maybe_sent }),
            ("unsent", None, Some(error)) => Standing::Queued(Phase::Unsent { tries, error, maybe_sent }),
            ("copy-due", Some(at), None) if !maybe_sent => Standing::Copy { stage: Stage::Due { at, tries }, filed_as },
            ("copy-asked", Some(since), None) if !maybe_sent => {
                Standing::Copy { stage: Stage::Asked { since, tries }, filed_as }
            }
            _ => return Err(Error::Corrupt(format!("a message in the outbox at an unknown stage “{tag}”"))),
        })
    }
}

#[cfg(test)]
mod tests;
