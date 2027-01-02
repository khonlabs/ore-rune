//! What each server is yet to be asked or sent, on disk: each synced message's request (a
//! `request` row and the mailboxes it names), when each was last changed beyond it (`waiting`),
//! the messages gone for good that their servers may have still, by their names there (`doomed`) or,
//! where Ore doesn't know those, by what they say (`sought`), where uploading each draft written here
//! stands (`upload`, or `refused_draft` once its server refused it), and the drafts whose uploads may
//! have left a copy there that Ore wasn't told of (`stray`). A message's are written with it, as they
//! now stand; a request and a change that waits go with its copy on its server, an upload with its draft.

use ore_core::{
    AccountId, Change, Changes, Deletion, DraftId, DraftVersion, Flags, Hold, Likeness, MailboxId, MessageId, Refile,
    RemoteRef, Request, SoughtDeletion, Stage, Stamp, Timestamp, Upload, UploadTry,
};
use rusqlite::types::ValueRef;
use rusqlite::{Connection, Transaction};

use crate::codec::{flags, id, key, micros, timestamp, unique, unique_hex};
use crate::load::{place, places};
use crate::rows::{Cell, Record, put, remove};
use crate::{Error, rows};

/// What a `request_mailbox` row says of a mailbox its request files the message in.
const IN: &str = "in";
/// What a `request_mailbox` row says of a mailbox its request files the message out of.
const OUT: &str = "out";
/// The stage in the `doomed` row of a message its server did all it lets Ore do with: `at` is when.
const TRASHED: &str = "trashed";

/// What the server of `message`, written as `record`, is yet to be asked of it, as `changes` say.
pub(crate) fn save_of(record: &Record<'_, '_>, message: MessageId, changes: &Changes) -> Result<(), Error> {
    request(record, changes.request(message))?;
    match changes.waiting(message) {
        Some(since) => record.put("waiting", &[("since", &micros(since))])?,
        None => record.remove("waiting")?,
    }
    upload(record, changes.upload(message))
}

/// What the servers are yet to be asked beside what each message is ([`save_of`]): the messages gone for good,
/// and the copies that uploads may have left.
pub(crate) fn save(tx: &Transaction<'_>, changes: &Changes) -> Result<(), Error> {
    for (account, reference, deletion) in changes.doomed() {
        let ((tag, at, tries), draft_copy, version) = match deletion {
            Deletion::Asked(stage) => (columns(stage), false, None),
            Deletion::LettingGo { version, stage } => (columns(stage), true, version.as_ref()),
            Deletion::Trashed { since } => ((TRASHED, micros(*since), 0), false, None),
        };
        let version = version.map(|version| version.as_str());
        put(
            tx,
            "doomed",
            &[("account", &key(account.0)?), ("name", &reference.as_str())],
            &[("stage", &tag), ("at", &at), ("tries", &tries), ("draft_copy", &draft_copy), ("version", &version)],
        )?;
    }
    for (account, reference) in changes.undoomed() {
        remove(tx, "doomed", &[("account", &key(account.0)?), ("name", &reference.as_str())])?;
    }
    for (message, mailbox, SoughtDeletion { account, likeness, was, since }) in changes.sought() {
        put(
            tx,
            "sought",
            &[("message", &key(message.0)?), ("mailbox", &key(mailbox.0)?)],
            &[
                ("account", &key(account.0)?),
                ("likeness", &likeness.as_str()),
                ("was", &was.as_ref().map(|was| was.as_str())),
                ("since", &micros(*since)),
            ],
        )?;
    }
    for (message, mailbox) in changes.no_longer_sought() {
        remove(tx, "sought", &[("message", &key(message.0)?), ("mailbox", &key(mailbox.0)?)])?;
    }
    for (UploadTry { account, draft, message_id }, since) in changes.strays() {
        let tried: [Cell<'_>; 3] =
            [("account", &key(account.0)?), ("draft", &draft.as_str()), ("message_id", message_id)];
        put(tx, "stray", &tried, &[("since", &micros(since))])?;
    }
    for UploadTry { account, draft, message_id } in changes.no_strays() {
        remove(tx, "stray", &[("account", &key(account.0)?), ("draft", &draft.as_str()), ("message_id", message_id)])?;
    }
    Ok(())
}

/// The message's request as it now stands, or none when its server is asked nothing.
fn request(record: &Record<'_, '_>, request: Option<&Request>) -> Result<(), Error> {
    let Some(Request { change, stage }) = request else { return record.remove("request") };
    let (refile, filed_in, filed_out): (Option<&str>, &[MailboxId], &[MailboxId]) = match &change.refile {
        None => (None, &[], &[]),
        Some(Refile::To(to)) => (Some("to"), to, &[]),
        Some(Refile::Labels { add, remove }) => (Some("labels"), add, remove),
    };
    let (tag, at, tries) = columns(stage);
    record.put(
        "request",
        &[
            ("set_flags", &change.set.bits()),
            ("clear_flags", &change.clear.bits()),
            ("refile", &refile),
            ("stage", &tag),
            ("at", &at),
            ("tries", &tries),
        ],
    )?;
    let mut named = Vec::new();
    for (mailboxes, side) in [(filed_in, IN), (filed_out, OUT)] {
        for mailbox in mailboxes {
            named.push([ValueRef::Integer(key(mailbox.0)?), side.into()]);
        }
    }
    record.put_list("request_mailbox", ["mailbox", "side"], &named)?;
    Ok(())
}

/// Where uploading the draft that the message is filed as now stands, or none when its server has the
/// draft's latest save: an `upload` row while it is on its way, a `refused_draft` row once its
/// server refused it.
fn upload(record: &Record<'_, '_>, upload: Option<&Upload>) -> Result<(), Error> {
    match upload {
        Some(Upload::Going { stamp, hold: _, stage }) => {
            let (tag, at, tries) = columns(stage);
            record.put(
                "upload",
                &[
                    ("saved", &micros(stamp.date)),
                    ("stamp", &unique_hex(stamp.unique)),
                    ("stage", &tag),
                    ("at", &at),
                    ("tries", &tries),
                ],
            )?;
            record.remove("refused_draft")
        }
        Some(Upload::Refused { why }) => {
            record.put("refused_draft", &[("why", why)])?;
            record.remove("upload")
        }
        None => {
            record.remove("upload")?;
            record.remove("refused_draft")
        }
    }
}

/// Where uploading each draft written here stood, by the message it is filed as: those on their
/// way, then those refused. None is being written as Ore opens, so none waits for more of it than
/// it did already.
pub(crate) fn uploads(connection: &Connection) -> Result<Vec<(MessageId, Upload)>, Error> {
    let going = "SELECT message, saved, stamp, stage, at, tries FROM upload ORDER BY message";
    let mut uploads = rows::read(connection, going, |row| {
        let stamp = Stamp { date: timestamp(row.get(1)?)?, unique: unique(rows::text(row, 2)?)? };
        let stage = stage(rows::text(row, 3)?, row.get(4)?, row.get(5)?)?;
        Ok((MessageId(id(row.get(0)?)?), Upload::Going { stamp, hold: Hold::Done, stage }))
    })?;
    uploads.extend(rows::read(connection, "SELECT message, why FROM refused_draft ORDER BY message", |row| {
        Ok((MessageId(id(row.get(0)?)?), Upload::Refused { why: row.get(1)? }))
    })?);
    Ok(uploads)
}

/// Each synced message's request, by message.
pub(crate) fn requests(connection: &Connection) -> Result<Vec<(MessageId, Request)>, Error> {
    let requests = "SELECT message, set_flags, clear_flags, refile, stage, at, tries FROM request ORDER BY message";
    let mut read = rows::read(connection, requests, |row| {
        let request = Read {
            set: flags(row.get(1)?)?,
            clear: flags(row.get(2)?)?,
            refile: row.get(3)?,
            stage: stage(rows::text(row, 4)?, row.get(5)?, row.get(6)?)?,
            filed_in: Vec::new(),
            filed_out: Vec::new(),
        };
        Ok((MessageId(id(row.get(0)?)?), request))
    })?;
    let places = places(read.iter().map(|(message, _)| *message));

    let named = "SELECT message, mailbox, side FROM request_mailbox ORDER BY message, mailbox";
    rows::each(connection, named, |row| {
        let place = place(&places, MessageId(id(row.get(0)?)?), "a mailbox a request names")?;
        let mailbox = MailboxId(id(row.get(1)?)?);
        let request = &mut read[place].1;
        match row.get::<_, String>(2)?.as_str() {
            IN => request.filed_in.push(mailbox),
            OUT => request.filed_out.push(mailbox),
            side => return Err(Error::Corrupt(format!("a request filing a message on an unknown side “{side}”"))),
        }
        Ok(())
    })?;
    read.into_iter().map(|(message, request)| Ok((message, request.request()?))).collect()
}

/// When each synced message was last changed beyond what its server had been asked, by message.
pub(crate) fn waiting(connection: &Connection) -> Result<Vec<(MessageId, Timestamp)>, Error> {
    rows::read(connection, "SELECT message, since FROM waiting ORDER BY message", |row| {
        Ok((MessageId(id(row.get(0)?)?), timestamp(row.get(1)?)?))
    })
}

/// The messages of each account's gone for good that its server may have still, by their names there.
pub(crate) fn doomed(connection: &Connection) -> Result<Vec<(AccountId, RemoteRef, Deletion)>, Error> {
    let doomed = "SELECT account, name, stage, at, tries, draft_copy, version FROM doomed ORDER BY account, name";
    rows::read(connection, doomed, |row| {
        let deletion = match row.get::<_, String>(2)?.as_str() {
            TRASHED => Deletion::Trashed { since: timestamp(row.get(3)?)? },
            tag => match (stage(tag, row.get(3)?, row.get(4)?)?, row.get(5)?) {
                (stage, false) => Deletion::Asked(stage),
                (stage, true) => {
                    Deletion::LettingGo { version: row.get::<_, Option<String>>(6)?.map(DraftVersion::new), stage }
                }
            },
        };
        Ok((AccountId(id(row.get(0)?)?), RemoteRef::new(row.get::<_, String>(1)?), deletion))
    })
}

/// The messages gone for good whose names on their servers Ore was yet to know, by the message each was and
/// a mailbox it may be in.
pub(crate) fn sought(connection: &Connection) -> Result<Vec<(MessageId, MailboxId, SoughtDeletion)>, Error> {
    let sought = "SELECT message, mailbox, account, likeness, was, since FROM sought ORDER BY message, mailbox";
    rows::read(connection, sought, |row| {
        let deletion = SoughtDeletion {
            account: AccountId(id(row.get(2)?)?),
            likeness: Likeness::new(row.get::<_, String>(3)?),
            was: row.get::<_, Option<String>>(4)?.map(RemoteRef::new),
            since: timestamp(row.get(5)?)?,
        };
        Ok((MessageId(id(row.get(0)?)?), MailboxId(id(row.get(1)?)?), deletion))
    })
}

/// The uploads that may have left a copy on their account's server that Ore wasn't told of, each with
/// when it went or was lost.
pub(crate) fn strays(connection: &Connection) -> Result<Vec<(UploadTry, Timestamp)>, Error> {
    let strays = "SELECT account, draft, message_id, since FROM stray ORDER BY account, draft, message_id";
    rows::read(connection, strays, |row| {
        let (account, draft) = (AccountId(id(row.get(0)?)?), DraftId::new(row.get::<_, String>(1)?));
        Ok((UploadTry { account, draft, message_id: row.get(2)? }, timestamp(row.get(3)?)?))
    })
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
