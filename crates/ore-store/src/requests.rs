//! What each server is yet to be asked or sent, on disk: each synced message's request (a
//! `request` row and the mailboxes it names), when each was last changed beyond it (`waiting`),
//! the messages gone for good that their servers may have still (`doomed`), where uploading each
//! draft written here stands (`upload`, or `refused_draft` once its server refused it), and the
//! drafts whose uploads may have left a copy there that Ore wasn't told of (`stray`). A message's are
//! written with it, as they now stand; a request and a change that waits go with its copy on its
//! server, an upload with its draft.

use ore_core::{
    AccountId, Change, Changes, Deletion, DraftId, DraftVersion, Flags, Hold, MailboxId, MessageId, Refile, RemoteRef,
    Request, Stage, Stamp, Timestamp, Upload, UploadTry,
};
use rusqlite::{Connection, Transaction, params};

use crate::Error;
use crate::codec::{flags, id, key, micros, timestamp, unique, unique_hex};
use crate::load::{place, places};

/// What a `request_mailbox` row says of a mailbox its request files the message in.
const IN: &str = "in";
/// What a `request_mailbox` row says of a mailbox its request files the message out of.
const OUT: &str = "out";
/// The stage in the `doomed` row of a message its server did all it lets Ore do with: `at` is when.
const TRASHED: &str = "trashed";

pub(crate) fn save(tx: &Transaction<'_>, changes: &Changes) -> Result<(), Error> {
    for message in changes.messages() {
        request(tx, message.id, changes.request(message.id))?;
        let id = key(message.id.0)?;
        match changes.waiting(message.id) {
            Some(since) => tx
                .prepare_cached(
                    "INSERT INTO waiting (message, since) VALUES (?1, ?2) ON CONFLICT (message) DO UPDATE SET since = ?2",
                )?
                .execute(params![id, micros(since)])?,
            None => tx.prepare_cached("DELETE FROM waiting WHERE message = ?1")?.execute([id])?,
        };
        upload(tx, message.id, changes.upload(message.id))?;
    }
    for (account, reference, deletion) in changes.doomed() {
        let ((tag, at, tries), draft_copy, version) = match deletion {
            Deletion::Asked(stage) => (columns(stage), false, None),
            Deletion::LettingGo { version, stage } => (columns(stage), true, version.as_ref()),
            Deletion::Trashed { since } => ((TRASHED, micros(*since), 0), false, None),
        };
        let version = version.map(|version| version.as_str());
        tx.prepare_cached(
            "INSERT INTO doomed (account, name, stage, at, tries, draft_copy, version)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT (account, name) DO UPDATE SET stage = ?3, at = ?4, tries = ?5, draft_copy = ?6, version = ?7",
        )?
        .execute(params![key(account.0)?, reference.as_str(), tag, at, tries, draft_copy, version])?;
    }
    for (account, reference) in changes.undoomed() {
        tx.prepare_cached("DELETE FROM doomed WHERE account = ?1 AND name = ?2")?
            .execute(params![key(account.0)?, reference.as_str()])?;
    }
    for (UploadTry { account, draft, message_id }, since) in changes.strays() {
        tx.prepare_cached(
            "INSERT INTO stray (account, draft, message_id, since) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (account, draft, message_id) DO UPDATE SET since = ?4",
        )?
        .execute(params![key(account.0)?, draft.as_str(), message_id, micros(since)])?;
    }
    for UploadTry { account, draft, message_id } in changes.no_strays() {
        tx.prepare_cached("DELETE FROM stray WHERE account = ?1 AND draft = ?2 AND message_id = ?3")?
            .execute(params![key(account.0)?, draft.as_str(), message_id])?;
    }
    Ok(())
}

/// `message`'s request as it now stands, or none when its server is asked nothing.
fn request(tx: &Transaction<'_>, message: MessageId, request: Option<&Request>) -> Result<(), Error> {
    let id = key(message.0)?;
    let Some(Request { change, stage }) = request else {
        tx.prepare_cached("DELETE FROM request WHERE message = ?1")?.execute([id])?;
        return Ok(());
    };
    let (refile, filed_in, filed_out): (Option<&str>, &[MailboxId], &[MailboxId]) = match &change.refile {
        None => (None, &[], &[]),
        Some(Refile::To(to)) => (Some("to"), to, &[]),
        Some(Refile::Labels { add, remove }) => (Some("labels"), add, remove),
    };
    let (tag, at, tries) = columns(stage);
    tx.prepare_cached(
        "INSERT INTO request (message, set_flags, clear_flags, refile, stage, at, tries)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT (message) DO UPDATE SET set_flags = ?2, clear_flags = ?3, refile = ?4, stage = ?5, at = ?6,
             tries = ?7",
    )?
    .execute(params![id, change.set.bits(), change.clear.bits(), refile, tag, at, tries])?;
    tx.prepare_cached("DELETE FROM request_mailbox WHERE message = ?1")?.execute([id])?;
    let mut named = tx.prepare_cached("INSERT INTO request_mailbox (message, mailbox, side) VALUES (?1, ?2, ?3)")?;
    for (mailboxes, side) in [(filed_in, IN), (filed_out, OUT)] {
        for mailbox in mailboxes {
            named.execute(params![id, key(mailbox.0)?, side])?;
        }
    }
    Ok(())
}

/// Where uploading the draft `message` is filed as now stands, or none when its server has the
/// draft's latest save: an `upload` row while it is on its way, a `refused_draft` row once its
/// server refused it.
fn upload(tx: &Transaction<'_>, message: MessageId, upload: Option<&Upload>) -> Result<(), Error> {
    let id = key(message.0)?;
    let forget = |table: &str| -> Result<(), Error> {
        tx.prepare_cached(&format!("DELETE FROM {table} WHERE message = ?1"))?.execute([id])?;
        Ok(())
    };
    match upload {
        Some(Upload::Going { stamp, hold: _, stage }) => {
            forget("refused_draft")?;
            let (tag, at, tries) = columns(stage);
            tx.prepare_cached(
                "INSERT INTO upload (message, saved, stamp, stage, at, tries) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT (message) DO UPDATE SET saved = ?2, stamp = ?3, stage = ?4, at = ?5, tries = ?6",
            )?
            .execute(params![id, micros(stamp.date), unique_hex(stamp.unique), tag, at, tries])?;
        }
        Some(Upload::Refused { why }) => {
            forget("upload")?;
            tx.prepare_cached(
                "INSERT INTO refused_draft (message, why) VALUES (?1, ?2) ON CONFLICT (message) DO UPDATE SET why = ?2",
            )?
            .execute(params![id, why])?;
        }
        None => {
            forget("upload")?;
            forget("refused_draft")?;
        }
    }
    Ok(())
}

/// Where uploading each draft written here stood, by the message it is filed as: those on their
/// way, then those refused. None is being written as Ore opens, so none waits for more of it than
/// it did already.
pub(crate) fn uploads(connection: &Connection) -> Result<Vec<(MessageId, Upload)>, Error> {
    let mut uploads = Vec::new();
    let mut statement =
        connection.prepare("SELECT message, saved, stamp, stage, at, tries FROM upload ORDER BY message")?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let stamp = Stamp { date: timestamp(row.get(1)?)?, unique: unique(&row.get::<_, String>(2)?)? };
        let stage = stage(&row.get::<_, String>(3)?, row.get(4)?, row.get(5)?)?;
        uploads.push((MessageId(id(row.get(0)?)?), Upload::Going { stamp, hold: Hold::Done, stage }));
    }
    let mut statement = connection.prepare("SELECT message, why FROM refused_draft ORDER BY message")?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        uploads.push((MessageId(id(row.get(0)?)?), Upload::Refused { why: row.get(1)? }));
    }
    Ok(uploads)
}

/// Each synced message's request, by message.
pub(crate) fn requests(connection: &Connection) -> Result<Vec<(MessageId, Request)>, Error> {
    let mut read = Vec::new();
    let mut statement = connection
        .prepare("SELECT message, set_flags, clear_flags, refile, stage, at, tries FROM request ORDER BY message")?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let message = MessageId(id(row.get(0)?)?);
        let request = Read {
            set: flags(row.get(1)?)?,
            clear: flags(row.get(2)?)?,
            refile: row.get(3)?,
            stage: stage(&row.get::<_, String>(4)?, row.get(5)?, row.get(6)?)?,
            filed_in: Vec::new(),
            filed_out: Vec::new(),
        };
        read.push((message, request));
    }
    let places = places(read.iter().map(|(message, _)| *message));

    let mut statement =
        connection.prepare("SELECT message, mailbox, side FROM request_mailbox ORDER BY message, mailbox")?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let place = place(&places, MessageId(id(row.get(0)?)?), "a mailbox a request names")?;
        let mailbox = MailboxId(id(row.get(1)?)?);
        let request = &mut read[place].1;
        match row.get::<_, String>(2)?.as_str() {
            IN => request.filed_in.push(mailbox),
            OUT => request.filed_out.push(mailbox),
            side => return Err(Error::Corrupt(format!("a request filing a message on an unknown side “{side}”"))),
        }
    }
    read.into_iter().map(|(message, request)| Ok((message, request.request()?))).collect()
}

/// When each synced message was last changed beyond what its server had been asked, by message.
pub(crate) fn waiting(connection: &Connection) -> Result<Vec<(MessageId, Timestamp)>, Error> {
    let mut waiting = Vec::new();
    let mut statement = connection.prepare("SELECT message, since FROM waiting ORDER BY message")?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        waiting.push((MessageId(id(row.get(0)?)?), timestamp(row.get(1)?)?));
    }
    Ok(waiting)
}

/// The messages of each account's gone for good that its server may have still, by their names there.
pub(crate) fn doomed(connection: &Connection) -> Result<Vec<(AccountId, RemoteRef, Deletion)>, Error> {
    let mut doomed = Vec::new();
    let mut statement = connection
        .prepare("SELECT account, name, stage, at, tries, draft_copy, version FROM doomed ORDER BY account, name")?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let account = AccountId(id(row.get(0)?)?);
        let reference = RemoteRef::new(row.get::<_, String>(1)?);
        let deletion = match row.get::<_, String>(2)?.as_str() {
            TRASHED => Deletion::Trashed { since: timestamp(row.get(3)?)? },
            tag => match (stage(tag, row.get(3)?, row.get(4)?)?, row.get(5)?) {
                (stage, false) => Deletion::Asked(stage),
                (stage, true) => {
                    Deletion::LettingGo { version: row.get::<_, Option<String>>(6)?.map(DraftVersion::new), stage }
                }
            },
        };
        doomed.push((account, reference, deletion));
    }
    Ok(doomed)
}

/// The uploads that may have left a copy on their account's server that Ore wasn't told of, each with
/// when it went or was lost.
pub(crate) fn strays(connection: &Connection) -> Result<Vec<(UploadTry, Timestamp)>, Error> {
    let mut strays = Vec::new();
    let mut statement = connection
        .prepare("SELECT account, draft, message_id, since FROM stray ORDER BY account, draft, message_id")?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let (account, draft) = (AccountId(id(row.get(0)?)?), DraftId::new(row.get::<_, String>(1)?));
        strays.push((UploadTry { account, draft, message_id: row.get(2)? }, timestamp(row.get(3)?)?));
    }
    Ok(strays)
}

/// A request as its rows hold it, before it is known to be one Ore writes.
struct Read {
    set: Flags,
    clear: Flags,
    refile: Option<String>,
    stage: Stage,
    filed_in: Vec<MailboxId>,
    filed_out: Vec<MailboxId>,
}

impl Read {
    /// The request these rows hold; a refile no Ore writes, or one naming mailboxes it doesn't
    /// file in or out of, is corrupt.
    fn request(self) -> Result<Request, Error> {
        let Read { set, clear, refile, stage, filed_in, filed_out } = self;
        let refile = match (refile.as_deref(), filed_in.is_empty(), filed_out.is_empty()) {
            (None, true, true) => None,
            (Some("to"), false, true) => Some(Refile::To(filed_in)),
            (Some("labels"), _, _) if !(filed_in.is_empty() && filed_out.is_empty()) => {
                Some(Refile::Labels { add: filed_in, remove: filed_out })
            }
            _ => return Err(Error::Corrupt(format!("a request filing a message as “{}”", refile.unwrap_or_default()))),
        };
        Ok(Request { change: Change { set, clear, refile }, stage })
    }
}

/// A stage as its columns hold it: whether it is due or asked, the moment it is due from or was
/// asked at, and how many times it has been asked.
pub(crate) fn columns(stage: &Stage) -> (&'static str, i64, u32) {
    match *stage {
        Stage::Due { at, tries } => ("due", micros(at), tries),
        Stage::Asked { since, tries } => ("asked", micros(since), tries),
    }
}

/// The stage [`columns`] wrote, read back.
pub(crate) fn stage(tag: &str, at: i64, tries: i64) -> Result<Stage, Error> {
    let at = timestamp(at)?;
    let tries = u32::try_from(tries).map_err(|_| Error::Corrupt(format!("a count of tries {tries}")))?;
    match tag {
        "due" => Ok(Stage::Due { at, tries }),
        "asked" => Ok(Stage::Asked { since: at, tries }),
        _ => Err(Error::Corrupt(format!("a request at an unknown stage “{tag}”"))),
    }
}

#[cfg(test)]
mod tests;
