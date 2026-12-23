//! What the person did to conversations whole ([`ore_core::Deed`]), a row each, until it is done to
//! all their servers have of them. What it was is a JSON object (json.rs) naming the kind of action.

use ore_core::{AccountId, Action, Changes, Deed, DeedId, MailboxId, MessageId, Seen};
use rusqlite::{Connection, Transaction};
use serde_json::Value;

use crate::codec::{id, items, key, list, micros, timestamp};
use crate::json::{self, Fields, Object, moment, moment_of};
use crate::rows::{put, remove};
use crate::{Error, rows};

/// Keeps the deeds `changes` note, and forgets those over.
pub(crate) fn save(tx: &Transaction<'_>, changes: &Changes) -> Result<(), Error> {
    for (id, Deed { account, message, action, seen: Seen { at, newest, held } }) in changes.deeds() {
        let held: Vec<String> = held.iter().cloned().collect();
        put(
            tx,
            "deed",
            &[("id", &key(id.0)?)],
            &[
                ("account", &key(account.0)?),
                ("message", &key(message.0)?),
                ("action", &json::text(&written(action))),
                ("at", &micros(*at)),
                ("newest", &newest.map(micros)),
                ("held", &list(&held)),
            ],
        )?;
    }
    for deed in changes.deeds_over() {
        remove(tx, "deed", &[("id", &key(deed.0)?)])?;
    }
    Ok(())
}

/// The deeds kept, in the order they were done.
pub(crate) fn load(connection: &Connection) -> Result<Vec<(DeedId, Deed)>, Error> {
    let deeds = "SELECT id, account, message, action, at, newest, held FROM deed ORDER BY id";
    rows::read(connection, deeds, |row| {
        let deed = Deed {
            account: AccountId(id(row.get(1)?)?),
            message: MessageId(id(row.get(2)?)?),
            action: read(&json::parse(&row.get::<_, String>(3)?, "deed")?)?,
            seen: Seen {
                at: timestamp(row.get(4)?)?,
                newest: row.get::<_, Option<i64>>(5)?.map(timestamp).transpose()?,
                held: items(&row.get::<_, String>(6)?)?.into_iter().collect(),
            },
        };
        Ok((DeedId(id(row.get(0)?)?), deed))
    })
}

/// `action` as its column holds it.
fn written(action: &Action) -> Value {
    let mailbox = |id: &MailboxId| Value::from(id.0);
    match action {
        Action::MarkRead(on) => Object::of_type("read").flag("on", *on),
        Action::Flag(on) => Object::of_type("flag").flag("on", *on),
        Action::MarkImportant(on) => Object::of_type("important").flag("on", *on),
        Action::Archive => Object::of_type("archive"),
        Action::Trash => Object::of_type("trash"),
        Action::MarkJunk => Object::of_type("junk"),
        Action::MoveToInbox => Object::of_type("inbox"),
        Action::Move { to, from } => Object::of_type("move").put("to", to.0).some("from", from.as_ref().map(mailbox)),
        Action::Labels { add, remove } => {
            Object::of_type("labels").list("add", add, mailbox).list("remove", remove, mailbox)
        }
        Action::Snooze { until } => Object::of_type("snooze").put("until", moment(*until)),
        Action::Mute(on) => Object::of_type("mute").flag("on", *on),
        Action::Sort(category) => Object::of_type("sort").tag("category", category),
        Action::DeleteForever => Object::of_type("delete"),
    }
    .done()
}

/// The action [`written`] wrote, read back.
fn read(value: &Value) -> Result<Action, Error> {
    let fields = Fields::of(value, "deed")?;
    let mailbox = |value: &Value| {
        let id = value.as_u64().map(MailboxId);
        id.ok_or_else(|| Error::Corrupt("a deed whose mailbox can’t be read".to_owned()))
    };
    Ok(match fields.kind()? {
        "read" => Action::MarkRead(fields.flag("on")?),
        "flag" => Action::Flag(fields.flag("on")?),
        "important" => Action::MarkImportant(fields.flag("on")?),
        "archive" => Action::Archive,
        "trash" => Action::Trash,
        "junk" => Action::MarkJunk,
        "inbox" => Action::MoveToInbox,
        "move" => Action::Move { to: fields.required("to", mailbox)?, from: fields.some("from", mailbox)? },
        "labels" => Action::Labels { add: fields.list("add", mailbox)?, remove: fields.list("remove", mailbox)? },
        "snooze" => Action::Snooze { until: fields.required("until", moment_of)? },
        "mute" => Action::Mute(fields.flag("on")?),
        "sort" => Action::Sort(fields.tag("category")?),
        "delete" => Action::DeleteForever,
        kind => return Err(fields.unknown(kind)),
    })
}

#[cfg(test)]
mod tests;
