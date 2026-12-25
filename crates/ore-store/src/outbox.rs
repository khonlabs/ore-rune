//! The outbox on disk: each message sent and not yet gone, as one `outbox` row and its files. What
//! a message says is written once, with it; after that only where it stands changes, and when it
//! is dated: a scheduled message is dated when it goes. Gone, it
//! leaves with its files, but for a message whose copy Ore is yet to file in its server's Sent:
//! the row stays, standing as that copy, until the copy is filed or given up. Taken back or thrown
//! away, it leaves at once: what it may have left among the drafts on its server is one `leftover`
//! row, of its names there and nothing it says, until that is taken away.

use ore_core::outbox::{Looks, Unclear, Untold};
use ore_core::{
    AccountId, Changes, Draft, Earlier, Left, Leftover, MessageId, OutboxId, Phase, Queued, RemoteRef, SentCopy, Stage,
    Stamp, Timestamp,
};
use rusqlite::{Connection, Row, Transaction, params};

use crate::codec::{Tagged, id, key, micros, tagged, tags, timestamp, unique, unique_hex};
use crate::drafts::{self, Holder};
use crate::rows::{put, remove};
use crate::{Error, requests, rows};

pub(crate) fn save(tx: &Transaction<'_>, changes: &Changes) -> Result<(), Error> {
    for queued in changes.queued() {
        let stamp = Stamped { stamp: queued.stamp, given: queued.given };
        message(tx, queued.id, &queued.draft, &stamp, &Columns::of(&queued.phase))?;
    }
    for copy in changes.sent_copies() {
        let stamp = Stamped { stamp: copy.stamp, given: copy.stamp.date };
        message(tx, copy.id, &copy.draft, &stamp, &Columns::of_copy(copy)?)?;
    }
    for left in changes.leftovers() {
        leftover(tx, left)?;
        remove(tx, "outbox", &[("id", &key(left.id.0)?)])?;
    }
    for gone in changes.unqueued() {
        for table in ["outbox", "leftover"] {
            remove(tx, table, &[("id", &key(gone.0)?)])?;
        }
    }
    Ok(())
}

/// What the outbox holds, as [`load`] reads it back: the messages on their way, those gone whose
/// copy for Sent is yet to be filed, and what others left on their servers, each oldest first.
pub(crate) struct Loaded {
    pub outbox: Vec<Queued>,
    pub sent_copies: Vec<SentCopy>,
    pub leftovers: Vec<Leftover>,
}

/// Writes what a message gone from the outbox left on its server, as it now stands.
fn leftover(tx: &Transaction<'_>, leftover: &Leftover) -> Result<(), Error> {
    let (tag, at, tries) = requests::columns(&leftover.stage);
    let (left, name) = left_columns(&leftover.left);
    put(
        tx,
        "leftover",
        &[("id", &key(leftover.id.0)?)],
        &[
            ("account", &key(leftover.account.0)?),
            ("message_id", &leftover.message_id),
            ("left_as", &left),
            ("left_name", &name.map(RemoteRef::as_str)),
            ("stage", &tag),
            ("at", &at),
            ("tries", &tries),
        ],
    )
}

/// What messages gone from the outbox left on their servers, oldest first.
fn leftovers(connection: &Connection) -> Result<Vec<Leftover>, Error> {
    let left_there = "SELECT id, account, message_id, left_as, left_name, stage, at, tries FROM leftover ORDER BY id";
    rows::read(connection, left_there, |row| {
        Ok(Leftover {
            id: OutboxId(id(row.get(0)?)?),
            account: AccountId(id(row.get(1)?)?),
            message_id: row.get(2)?,
            left: left(row.get(3)?, row.get(4)?)?,
            stage: requests::stage(rows::text(row, 5)?, row.get(6)?, row.get(7)?)?,
        })
    })
}

/// What there may be of a message on its server before it goes as its columns hold it: what it is, none
/// for nothing, and its name where that is known.
fn left_columns(left: &Left) -> (Option<&'static str>, Option<&RemoteRef>) {
    let tag = match left {
        Left::Nothing => None,
        Left::Unnamed => Some("unnamed"),
        Left::Spoiled(_) => Some("spoiled"),
        Left::Ready(_) => Some("ready"),
    };
    (tag, left.name())
}

/// What the columns [`left_columns`] writes hold.
fn left(tag: Option<String>, name: Option<String>) -> Result<Left, Error> {
    Ok(match (tag.as_deref(), name.map(RemoteRef::new)) {
        (None, None) => Left::Nothing,
        (Some("unnamed"), None) => Left::Unnamed,
        (Some("spoiled"), Some(name)) => Left::Spoiled(name),
        (Some("ready"), Some(name)) => Left::Ready(name),
        (tag, _) => return Err(Error::Corrupt(format!("something on a server left as “{}”", tag.unwrap_or_default()))),
    })
}

/// When a message is dated and what its Message-ID is made from, and when it was given to Ore to send. On
/// disk its date has a column; the rest is one text, the number in hex, and after an `@` when it was
/// given, where that is another time than its date.
struct Stamped {
    stamp: Stamp,
    given: Timestamp,
}

impl Stamped {
    fn text(&self) -> String {
        let Self { stamp: Stamp { date, unique }, given } = *self;
        let unique = unique_hex(unique);
        if given == date { unique } else { format!("{unique}@{}", micros(given)) }
    }

    /// The one dated `date` whose [`text`](Self::text) reads so.
    fn read(date: Timestamp, text: &str) -> Result<Self, Error> {
        let Some((hex, given)) = text.split_once('@') else {
            return Ok(Self { stamp: Stamp { date, unique: unique(text)? }, given: date });
        };
        let given = given.parse().map_err(|_| Error::Corrupt(format!("a message given to send at “{given}”")))?;
        Ok(Self { stamp: Stamp { date, unique: unique(hex)? }, given: timestamp(given)? })
    }
}

/// Writes message `id`, `draft` stamped `stamp`, standing as `columns` say, and its files the first time.
fn message(tx: &Transaction<'_>, id: OutboxId, draft: &Draft, stamp: &Stamped, columns: &Columns) -> Result<(), Error> {
    let id = key(id.0)?;
    let (left, name) = left_columns(&columns.left);
    drafts::save(
        tx,
        Holder::Outbox,
        id,
        draft,
        &[
            ("account", &key(draft.account.0)?),
            ("draft", &draft.id.as_str()),
            ("sent", &micros(stamp.stamp.date)),
            ("stamp", &stamp.text()),
            ("stage", &columns.tag),
            ("due", &columns.due.map(micros)),
            ("tries", &columns.tries),
            ("error", &columns.error),
            ("maybe_sent", &columns.maybe_sent),
            ("filed_as", &columns.filed_as),
            ("left_as", &left),
            ("left_name", &name.map(RemoteRef::as_str)),
            ("looks", &columns.looks),
            ("asked", &columns.asked),
            ("untold_since", &columns.untold_since.map(micros)),
        ],
    )?;
    let mut file = tx.prepare_cached(
        "INSERT INTO outbox_file (message, position, name, mime_type, data) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (message, position) DO NOTHING",
    )?;
    for (position, attached) in draft.files.iter().enumerate() {
        file.execute(params![id, position as i64, attached.name, attached.mime_type, &attached.data[..]])?;
    }
    Ok(())
}

/// Each message in the outbox, oldest first.
pub(crate) fn load(connection: &Connection) -> Result<Loaded, Error> {
    let drafts = drafts::load(connection, Holder::Outbox)?;
    let standing =
        "SELECT sent, stamp, stage, due, tries, error, maybe_sent, filed_as, left_as, left_name, looks, asked,
                    untold_since FROM outbox ORDER BY id";
    let standing = rows::read(connection, standing, read)?;

    let mut loaded = Loaded { outbox: Vec::new(), sent_copies: Vec::new(), leftovers: leftovers(connection)? };
    for ((key, draft), (Stamped { stamp, given }, standing)) in drafts.into_iter().zip(standing) {
        let id = OutboxId(id(key)?);
        match standing {
            Standing::Queued(phase) => loaded.outbox.push(Queued { id, draft, stamp, given, phase }),
            Standing::Copy { stage, filed_as } => {
                loaded.sent_copies.push(SentCopy { id, draft, stamp, filed_as, stage });
            }
        }
    }
    Ok(loaded)
}

/// When a row's message was sent, and where it stands.
fn read(row: &Row<'_>) -> Result<(Stamped, Standing), Error> {
    let stamp = Stamped::read(timestamp(row.get(0)?)?, rows::text(row, 1)?)?;
    let count = |column: usize| -> Result<u32, Error> {
        u32::try_from(row.get::<_, i64>(column)?).map_err(|_| Error::Corrupt("a count of tries".to_owned()))
    };
    let columns = Columns {
        tag: row.get::<_, String>(2)?,
        due: row.get::<_, Option<i64>>(3)?.map(timestamp).transpose()?,
        tries: count(4)?,
        error: row.get(5)?,
        maybe_sent: row.get(6)?,
        filed_as: row.get(7)?,
        left: left(row.get(8)?, row.get(9)?)?,
        looks: count(10)?,
        asked: count(11)?,
        untold_since: row.get::<_, Option<i64>>(12)?.map(timestamp).transpose()?,
    };
    Ok((stamp, columns.standing()?))
}

/// Where a message of the outbox stands: on its way, or gone with its copy for Sent yet to be
/// filed on its server.
enum Standing {
    Queued(Phase),
    Copy { stage: Stage, filed_as: Option<MessageId> },
}

/// The tags of a message its server is to be asked after, and is being: what the last looks for it found
/// follows, after a `-`.
const SETTLING_DUE: &str = "settling-due";
const SETTLING_ASKED: &str = "settling-asked";

/// `tag` without what looks found, and that, where it is of a message being settled that has it.
fn settling_tag(tag: &str) -> Result<(&str, Option<Unclear>), Error> {
    for settling in [SETTLING_DUE, SETTLING_ASKED] {
        if let Some(found) = tag.strip_prefix(settling).and_then(|rest| rest.strip_prefix('-')) {
            return Ok((settling, Some(tagged(found)?)));
        }
    }
    Ok((tag, None))
}

/// Where a message stands as its columns hold it: a tag, and what each place carries, the rest
/// left empty. A copy for Sent is due from `due`, or was asked for at `due`, and stands here
/// meanwhile as the message `filed_as`. What became of a message is asked of its server from `due`,
/// or was at `due`, for the `asked`th time since it last answered. What its last `looks` in a row found
/// ends the tag, where there were any: a file from before that was kept has their number alone, of whatever
/// they found, and they are begun anew. What a message is sent or looked for by, where its server named
/// it, is what is `left` there, ready to go. One to be made ready again, whose server can't say
/// `untold_since` whether an earlier try sent it, has how often it couldn't in `looks`.
struct Columns {
    tag: String,
    due: Option<Timestamp>,
    tries: u32,
    error: Option<String>,
    maybe_sent: bool,
    filed_as: Option<i64>,
    left: Left,
    looks: u32,
    asked: u32,
    untold_since: Option<Timestamp>,
}

tags!("what a look found", Unclear {
    Draft => "draft",
    Going => "going",
    Nothing => "nothing",
});

impl Columns {
    const EMPTY: Self = Columns {
        tag: String::new(),
        due: None,
        tries: 0,
        error: None,
        maybe_sent: false,
        filed_as: None,
        left: Left::Nothing,
        looks: 0,
        asked: 0,
        untold_since: None,
    };

    /// These, with what is known of the `earlier` tries.
    fn after(self, earlier: Earlier) -> Self {
        match earlier {
            Earlier::Unsent => self,
            Earlier::Untold(Untold { times, since }) => Self { looks: times, untold_since: Some(since), ..self },
            Earlier::Risked => Self { maybe_sent: true, ..self },
        }
    }

    /// What is known of the tries before.
    fn earlier(&self) -> Earlier {
        match self.untold_since {
            Some(since) => Earlier::Untold(Untold { times: self.looks, since }),
            None if self.maybe_sent => Earlier::Risked,
            None => Earlier::Unsent,
        }
    }

    fn of(phase: &Phase) -> Self {
        match phase.clone() {
            Phase::Held { until } => Columns { tag: "held".to_owned(), due: Some(until), ..Self::EMPTY },
            Phase::Scheduled { at } => Columns { tag: "scheduled".to_owned(), due: Some(at), ..Self::EMPTY },
            Phase::Preparing { tries, earlier, left } => {
                Columns { tag: "preparing".to_owned(), tries, left, ..Self::EMPTY }.after(earlier)
            }
            Phase::Sending { tries, maybe_sent, name } => {
                let left = name.map_or(Left::Nothing, Left::Ready);
                Columns { tag: "sending".to_owned(), tries, maybe_sent, left, ..Self::EMPTY }
            }
            Phase::Settling { tries, maybe_sent, name, error, looks, stage } => {
                let (tag, due, asked) = match stage {
                    Stage::Due { at, tries } => (SETTLING_DUE, at, tries),
                    Stage::Asked { since, tries } => (SETTLING_ASKED, since, tries),
                };
                let (tag, looks) = match looks {
                    Some(Looks { found, times }) => (format!("{tag}-{}", found.tag()), times),
                    None => (tag.to_owned(), 0),
                };
                let (due, error, left) = (Some(due), Some(error), name.map_or(Left::Nothing, Left::Ready));
                Columns { tag, due, tries, error, maybe_sent, left, looks, asked, ..Self::EMPTY }
            }
            Phase::Retrying { at, tries, error, earlier, left } => {
                let (due, error) = (Some(at), Some(error));
                Columns { tag: "retrying".to_owned(), due, tries, error, left, ..Self::EMPTY }.after(earlier)
            }
            Phase::Unsent { tries, error, maybe_sent, left } => {
                Columns { tag: "unsent".to_owned(), tries, error: Some(error), maybe_sent, left, ..Self::EMPTY }
            }
        }
    }

    fn of_copy(copy: &SentCopy) -> Result<Self, Error> {
        let (tag, due, tries) = match copy.stage {
            Stage::Due { at, tries } => ("copy-due", at, tries),
            Stage::Asked { since, tries } => ("copy-asked", since, tries),
        };
        let filed_as = copy.filed_as.map(|message| key(message.0)).transpose()?;
        Ok(Columns { tag: tag.to_owned(), due: Some(due), tries, filed_as, ..Self::EMPTY })
    }

    /// Where these columns say the message stands; a tag no Ore writes, or a place missing what it
    /// carries, is corrupt.
    fn standing(self) -> Result<Standing, Error> {
        let earlier = self.earlier();
        let Columns { tag, due, tries, error, maybe_sent, filed_as, left, looks, asked, untold_since: _ } = self;
        let filed_as = filed_as.map(|message| id(message).map(MessageId)).transpose()?;
        let (stage, found) = settling_tag(&tag)?;
        let looks = found.map(|found| Looks { found, times: looks });
        let settling = |name, error, stage| Phase::Settling { tries, maybe_sent, name, error, looks, stage };
        let phase = match (stage, due, error, left) {
            ("held", Some(until), None, Left::Nothing) => Phase::Held { until },
            ("scheduled", Some(at), None, Left::Nothing) => Phase::Scheduled { at },
            ("preparing", None, None, left) => Phase::Preparing { tries, earlier, left },
            ("sending", None, None, left @ (Left::Nothing | Left::Ready(_))) => {
                Phase::Sending { tries, maybe_sent, name: left.into_name() }
            }
            (SETTLING_DUE, Some(at), Some(error), left @ (Left::Nothing | Left::Ready(_))) => {
                settling(left.into_name(), error, Stage::Due { at, tries: asked })
            }
            (SETTLING_ASKED, Some(since), Some(error), left @ (Left::Nothing | Left::Ready(_))) => {
                settling(left.into_name(), error, Stage::Asked { since, tries: asked })
            }
            ("retrying", Some(at), Some(error), left) => Phase::Retrying { at, tries, error, earlier, left },
            ("unsent", None, Some(error), left) => Phase::Unsent { tries, error, maybe_sent, left },
            ("copy-due", Some(at), None, Left::Nothing) if !maybe_sent => {
                return Ok(Standing::Copy { stage: Stage::Due { at, tries }, filed_as });
            }
            ("copy-asked", Some(since), None, Left::Nothing) if !maybe_sent => {
                return Ok(Standing::Copy { stage: Stage::Asked { since, tries }, filed_as });
            }
            _ => return Err(Error::Corrupt(format!("a message in the outbox at an unknown stage “{tag}”"))),
        };
        Ok(Standing::Queued(phase))
    }
}

#[cfg(test)]
mod tests;
