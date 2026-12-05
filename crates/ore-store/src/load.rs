//! Reading back what [`save`](crate::save) wrote: everything a store is restored from, and one
//! body at a time. A row that names a record not there, or a value no Ore writes, is
//! [`Error::Corrupt`]: the store would be built wrong from it, so it isn't built at all.

use std::collections::HashMap;
use std::hash::Hash;
use std::io::{self, Write};
use std::sync::Arc;

use ore_core::{
    Account, AccountId, Address, Attachment, Body, Flags, InlineImage, Mailbox, MailboxId, MessageId, NewMessage,
    Saved, SenderAlias,
};
use rusqlite::{Connection, MAIN_DB, OptionalExtension, params};

use crate::Error;
use crate::codec::{Field, id, items, key, tagged, timestamp};

pub(crate) fn saved(connection: &Connection) -> Result<Saved, Error> {
    Ok(Saved { accounts: accounts(connection)?, messages: messages(connection)? })
}

/// Each account with its aliases and mailboxes, the accounts in sidebar order.
fn accounts(connection: &Connection) -> Result<Vec<(Account, Vec<Mailbox>)>, Error> {
    let mut accounts = Vec::new();
    let mut statement = connection.prepare(
        "SELECT id, provider, organization, email, display_name, nickname, signature FROM account
         ORDER BY position, id",
    )?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let account = Account {
            id: AccountId(id(row.get(0)?)?),
            provider: tagged(&row.get::<_, String>(1)?)?,
            organization: tagged(&row.get::<_, String>(2)?)?,
            email: row.get(3)?,
            display_name: row.get(4)?,
            nickname: row.get(5)?,
            aliases: Vec::new(),
            signature: row.get(6)?,
        };
        accounts.push((account, Vec::new()));
    }
    let places = places(accounts.iter().map(|(account, _)| account.id));

    let mut statement =
        connection.prepare("SELECT account, email, name, reply_to, is_own FROM alias ORDER BY account, position")?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let place = place(&places, AccountId(id(row.get(0)?)?), "an alias")?;
        let alias = SenderAlias { email: row.get(1)?, name: row.get(2)?, reply_to: row.get(3)?, is_own: row.get(4)? };
        accounts[place].0.aliases.push(alias);
    }

    let mut statement = connection.prepare("SELECT id, account, role, name, path FROM mailbox ORDER BY id")?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let account = AccountId(id(row.get(1)?)?);
        let place = place(&places, account, "a mailbox")?;
        let mailbox = Mailbox {
            id: MailboxId(id(row.get(0)?)?),
            account,
            role: tagged(&row.get::<_, String>(2)?)?,
            name: row.get(3)?,
            path: items(&row.get::<_, String>(4)?)?,
        };
        accounts[place].1.push(mailbox);
    }
    Ok(accounts)
}

/// Every message with the id it was given, with its filings, addresses and attachments.
fn messages(connection: &Connection) -> Result<Vec<(MessageId, NewMessage)>, Error> {
    let mut messages = Vec::new();
    let mut statement = connection.prepare(
        "SELECT id, account, subject, preview, received, flags, message_id, in_reply_to, refs, thread_hint
         FROM message ORDER BY id",
    )?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let bits: u8 = row.get(5)?;
        let flags = Flags::from_bits(bits);
        if flags.bits() != bits {
            return Err(Error::Corrupt(format!("unknown message flags {bits:#b}")));
        }
        let message = NewMessage {
            account: AccountId(id(row.get(1)?)?),
            subject: row.get(2)?,
            preview: row.get(3)?,
            received: timestamp(row.get(4)?)?,
            flags,
            message_id: row.get(6)?,
            in_reply_to: row.get(7)?,
            references: items(&row.get::<_, String>(8)?)?,
            thread_hint: row.get(9)?,
            ..NewMessage::default()
        };
        messages.push((MessageId(id(row.get(0)?)?), message));
    }
    let places = places(messages.iter().map(|(id, _)| *id));

    let mut statement = connection.prepare("SELECT message, mailbox FROM filed ORDER BY message, mailbox")?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let place = place(&places, MessageId(id(row.get(0)?)?), "a filing")?;
        messages[place].1.mailboxes.push(MailboxId(id(row.get(1)?)?));
    }

    let mut statement =
        connection.prepare("SELECT message, field, name, email FROM address ORDER BY message, field, position")?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let place = place(&places, MessageId(id(row.get(0)?)?), "an address")?;
        let message = &mut messages[place].1;
        let address = Address { name: row.get(2)?, email: row.get(3)? };
        match Field::from_code(row.get(1)?)? {
            Field::From => message.from = address,
            Field::To => message.to.push(address),
            Field::Cc => message.cc.push(address),
            Field::Bcc => message.bcc.push(address),
            Field::ReplyTo => message.reply_to.push(address),
        }
    }

    let mut statement = connection.prepare(
        "SELECT message, part, name, sent_as, mime_type, size, content_id, inline
         FROM attachment ORDER BY message, position",
    )?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let place = place(&places, MessageId(id(row.get(0)?)?), "an attachment")?;
        let attachment = Attachment {
            part: row.get(1)?,
            name: row.get(2)?,
            sent_as: row.get(3)?,
            mime_type: row.get(4)?,
            size: id(row.get(5)?)?,
            content_id: row.get(6)?,
            inline: row.get(7)?,
        };
        messages[place].1.attachments.push(attachment);
    }
    Ok(messages)
}

/// Copies the bytes of `message`'s file `part` to `to`, a little at a time; `false` when they
/// aren't saved.
pub(crate) fn file(
    connection: &Connection,
    message: MessageId,
    part: &str,
    to: &mut impl Write,
) -> Result<bool, Error> {
    let row: Option<i64> = connection
        .prepare_cached("SELECT rowid FROM file WHERE message = ?1 AND part = ?2")?
        .query_row(params![key(message.0)?, part], |row| row.get(0))
        .optional()?;
    let Some(row) = row else { return Ok(false) };
    let mut data = connection.blob_open(MAIN_DB, "file", "data", row, true)?;
    io::copy(&mut data, to).map_err(Error::Output)?;
    Ok(true)
}

pub(crate) fn body(connection: &Connection, message: MessageId) -> Result<Option<Body>, Error> {
    let message = key(message.0)?;
    let body = connection
        .prepare_cached("SELECT text, html, plain FROM body WHERE message = ?1")?
        .query_row([message], |row| {
            Ok(Body { text: row.get(0)?, html: row.get(1)?, plain: row.get(2)?, images: Vec::new() })
        })
        .optional()?;
    let Some(mut body) = body else {
        return Ok(None);
    };
    body.images = connection
        .prepare_cached("SELECT content_id, mime_type, data FROM inline_image WHERE message = ?1 ORDER BY position")?
        .query_map([message], |row| {
            let data: Vec<u8> = row.get(2)?;
            Ok(InlineImage { content_id: row.get(0)?, mime_type: row.get(1)?, data: Arc::from(data) })
        })?
        .collect::<Result<_, _>>()?;
    Ok(Some(body))
}

/// Where each record sits in the list being built.
fn places<K: Hash + Eq>(keys: impl Iterator<Item = K>) -> HashMap<K, usize> {
    keys.enumerate().map(|(place, key)| (key, place)).collect()
}

/// The place of the record `key` names, for a row (`what`) that belongs to it.
fn place<K: Hash + Eq + std::fmt::Debug>(places: &HashMap<K, usize>, key: K, what: &str) -> Result<usize, Error> {
    places.get(&key).copied().ok_or_else(|| Error::Corrupt(format!("{what} of {key:?}, which isn't there")))
}
