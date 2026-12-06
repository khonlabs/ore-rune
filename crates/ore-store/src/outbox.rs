//! The outbox on disk: each message sent and not yet gone, as one `outbox` row and its files. What
//! a message says is written once, with it; after that only where it stands changes, and it goes,
//! its files with it, once it has gone, been taken back or thrown away.

use std::sync::Arc;

use ore_core::{AccountId, Changes, Draft, DraftId, OutboxId, OutgoingAttachment, Phase, Queued, Stamp};
use rusqlite::{Connection, Row, Transaction, params};

use crate::Error;
use crate::codec::{id, items, key, list, micros, timestamp};
use crate::load::{place, places, signature};

pub(crate) fn save(tx: &Transaction<'_>, changes: &Changes) -> Result<(), Error> {
    for queued in changes.queued() {
        message(tx, queued)?;
    }
    for gone in changes.unqueued() {
        tx.prepare_cached("DELETE FROM outbox WHERE id = ?1")?.execute([key(gone.0)?])?;
    }
    Ok(())
}

/// Writes `queued` as it now stands: the whole message the first time, where it stands after.
fn message(tx: &Transaction<'_>, queued: &Queued) -> Result<(), Error> {
    let id = key(queued.id.0)?;
    let draft = &queued.draft;
    let stage = Stage::of(&queued.phase);
    tx.prepare_cached(
        "INSERT INTO outbox (id, account, draft, sender, recipients_to, recipients_cc, recipients_bcc, subject, text,
             in_reply_to, refs, signature, signature_after, sent, stamp, stage, due, tries, error, maybe_sent)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20)
         ON CONFLICT (id) DO UPDATE SET stage = ?16, due = ?17, tries = ?18, error = ?19, maybe_sent = ?20",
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
        micros(queued.stamp.date),
        format!("{:032x}", queued.stamp.unique),
        stage.tag,
        stage.due.map(micros),
        stage.tries,
        stage.error,
        stage.maybe_sent,
    ])?;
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
pub(crate) fn load(connection: &Connection) -> Result<Vec<Queued>, Error> {
    let mut outbox = Vec::new();
    let mut statement = connection.prepare(
        "SELECT id, account, draft, sender, recipients_to, recipients_cc, recipients_bcc, subject, text, in_reply_to,
             refs, signature, signature_after, sent, stamp, stage, due, tries, error, maybe_sent
         FROM outbox ORDER BY id",
    )?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        outbox.push(queued(row)?);
    }
    let places = places(outbox.iter().map(|queued| queued.id));

    let mut statement =
        connection.prepare("SELECT message, name, mime_type, data FROM outbox_file ORDER BY message, position")?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let place = place(&places, OutboxId(id(row.get(0)?)?), "a file in the outbox")?;
        let data: Vec<u8> = row.get(3)?;
        let file = OutgoingAttachment { name: row.get(1)?, mime_type: row.get(2)?, data: Arc::from(data) };
        outbox[place].draft.files.push(file);
    }
    Ok(outbox)
}

fn queued(row: &Row<'_>) -> Result<Queued, Error> {
    let draft = Draft {
        id: DraftId::new(row.get::<_, String>(2)?),
        account: AccountId(id(row.get(1)?)?),
        from: row.get(3)?,
        to: row.get(4)?,
        cc: row.get(5)?,
        bcc: row.get(6)?,
        subject: row.get(7)?,
        text: row.get(8)?,
        files: Vec::new(),
        in_reply_to: row.get(9)?,
        references: items(&row.get::<_, String>(10)?)?,
        signature: signature(row.get(11)?, row.get(12)?)?,
    };
    let stamp = Stamp { date: timestamp(row.get(13)?)?, unique: unique(&row.get::<_, String>(14)?)? };
    let tries = u32::try_from(row.get::<_, i64>(17)?).map_err(|_| Error::Corrupt("a count of tries".to_owned()))?;
    let stage = Stage {
        tag: row.get::<_, String>(15)?,
        due: row.get::<_, Option<i64>>(16)?.map(timestamp).transpose()?,
        tries,
        error: row.get(18)?,
        maybe_sent: row.get(19)?,
    };
    Ok(Queued { id: OutboxId(id(row.get(0)?)?), draft, stamp, phase: stage.phase()? })
}

/// The number a stamp's Message-ID is made from, as [`message`] wrote it.
fn unique(hex: &str) -> Result<u128, Error> {
    let read = (hex.len() == 32).then(|| u128::from_str_radix(hex, 16).ok()).flatten();
    read.ok_or_else(|| Error::Corrupt(format!("a message stamp “{hex}”")))
}

/// A [`Phase`] as its columns hold it: a tag, and what each phase carries, the rest left empty.
struct Stage<T> {
    tag: T,
    due: Option<ore_core::Timestamp>,
    tries: u32,
    error: Option<String>,
    maybe_sent: bool,
}

impl Stage<&'static str> {
    fn of(phase: &Phase) -> Self {
        let empty = Stage { tag: "", due: None, tries: 0, error: None, maybe_sent: false };
        match phase {
            Phase::Held { until } => Stage { tag: "held", due: Some(*until), ..empty },
            Phase::Sending { tries } => Stage { tag: "sending", tries: *tries, ..empty },
            Phase::Retrying { at, tries, error } => {
                Stage { tag: "retrying", due: Some(*at), tries: *tries, error: Some(error.clone()), ..empty }
            }
            Phase::Unsent { tries, error, maybe_sent } => {
                Stage { tag: "unsent", tries: *tries, error: Some(error.clone()), maybe_sent: *maybe_sent, ..empty }
            }
        }
    }
}

impl Stage<String> {
    /// The phase these columns hold; a tag no Ore writes, or a phase missing what it carries, is
    /// corrupt.
    fn phase(self) -> Result<Phase, Error> {
        let Stage { tag, due, tries, error, maybe_sent } = self;
        Ok(match (tag.as_str(), due, error) {
            ("held", Some(until), None) => Phase::Held { until },
            ("sending", None, None) => Phase::Sending { tries },
            ("retrying", Some(at), Some(error)) => Phase::Retrying { at, tries, error },
            ("unsent", None, Some(error)) => Phase::Unsent { tries, error, maybe_sent },
            _ => return Err(Error::Corrupt(format!("a message in the outbox at an unknown stage “{tag}”"))),
        })
    }
}

#[cfg(test)]
mod tests;
