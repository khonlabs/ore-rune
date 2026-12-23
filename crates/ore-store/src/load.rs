//! Reading back what [`save`](crate::save) wrote: everything a store is restored from, and one
//! body at a time. A row that names a record not there, or a value no Ore writes, is
//! [`Error::Corrupt`]: the store would be built wrong from it, so it isn't built at all.

use std::collections::HashMap;
use std::hash::Hash;
use std::io::{self, Write};
use std::sync::Arc;

use ore_core::{
    Account, AccountId, Address, Attachment, Attachments, Body, Draft, DraftId, DraftVersion, InlineImage, Mailbox,
    MailboxId, MessageId, NewMessage, OutgoingAttachment, Progress, RemoteMailboxId, RemoteRef, Saved, SenderAlias,
    Server, ServerCopy, Servers, Signature, SyncCursor, SyncScope, Wording,
};
use rusqlite::{Connection, MAIN_DB, OptionalExtension, params};

use crate::codec::{Field, IMAP, SMTP, flags, id, items, key, provider, scope_of, tagged, timestamp};
use crate::enclosures::{self, Pictures};
use crate::pictures::{self, Holder};
use crate::{Error, deeds, mutes, outbox, requests, secrets, snoozes};
use crate::{filters, formattings, sorted};

pub(crate) fn saved(connection: &Connection) -> Result<Saved, Error> {
    let outbox::Loaded { outbox, sent_copies, leftovers } = outbox::load(connection)?;
    Ok(Saved {
        accounts: accounts(connection)?,
        messages: messages(connection)?,
        drafts: drafts(connection)?,
        outbox,
        sent_copies,
        leftovers,
        servers: servers(connection)?,
        progress: progress(connection)?,
        requests: requests::requests(connection)?,
        waiting: requests::waiting(connection)?,
        doomed: requests::doomed(connection)?,
        uploads: requests::uploads(connection)?,
        strays: requests::strays(connection)?,
        secrets_to_forget: secrets::load(connection)?,
        snoozes: snoozes::load(connection)?,
        mutes: mutes::load(connection)?,
        deeds: deeds::load(connection)?,
        last_mailbox: last_given(connection, "last_mailbox")?.map(MailboxId),
        last_message: last_given(connection, "last_message")?.map(MessageId),
    })
}

/// The last id given, as `table` keeps it; none before the first.
fn last_given(connection: &Connection, table: &str) -> Result<Option<u64>, Error> {
    let last = connection.query_row(&format!("SELECT id FROM {table}"), [], |row| row.get(0)).optional()?;
    last.map(id).transpose()
}

/// Each account with its aliases and mailboxes, the accounts in sidebar order.
fn accounts(connection: &Connection) -> Result<Vec<(Account, Vec<Mailbox>)>, Error> {
    let mut servers = account_servers(connection)?;
    let mut accounts = Vec::new();
    let mut statement = connection.prepare(
        "SELECT id, provider, organization, email, display_name, nickname, signature, filters, blocked, sorted
         FROM account ORDER BY position, id",
    )?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let account_id = AccountId(id(row.get(0)?)?);
        let account = Account {
            id: account_id,
            provider: provider(&row.get::<_, String>(1)?, servers.remove(&account_id))?,
            organization: tagged(&row.get::<_, String>(2)?)?,
            email: row.get(3)?,
            display_name: row.get(4)?,
            nickname: row.get(5)?,
            aliases: Vec::new(),
            signature: row.get(6)?,
            filters: filters::read(&row.get::<_, String>(7)?)?,
            blocked: items(&row.get::<_, String>(8)?)?,
            sorted: sorted::read(&row.get::<_, String>(9)?)?,
        };
        accounts.push((account, Vec::new()));
    }
    if !servers.is_empty() {
        return Err(Error::Corrupt("servers kept for an account not there".into()));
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

    let mut statement =
        connection.prepare("SELECT id, account, role, name, path, remote, within FROM mailbox ORDER BY id")?;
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
            remote: row.get::<_, Option<String>>(5)?.map(RemoteMailboxId::new),
            within: row.get::<_, Option<String>>(6)?.map(|tag| tagged(&tag)).transpose()?,
        };
        accounts[place].1.push(mailbox);
    }
    Ok(accounts)
}

/// The servers kept for each account that keeps its mail on IMAP: one row for its IMAP server
/// and one for its SMTP server, never only one of them.
fn account_servers(connection: &Connection) -> Result<HashMap<AccountId, Servers>, Error> {
    let mut halves: HashMap<AccountId, (Option<Server>, Option<Server>)> = HashMap::new();
    let mut statement =
        connection.prepare("SELECT account, protocol, host, port, security, username FROM account_server")?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let account = AccountId(id(row.get(0)?)?);
        let port = row.get::<_, i64>(3)?;
        let server = Server {
            host: row.get(2)?,
            port: u16::try_from(port).map_err(|_| Error::Corrupt(format!("a server on port {port}")))?,
            security: tagged(&row.get::<_, String>(4)?)?,
            username: row.get(5)?,
        };
        let (imap, smtp) = halves.entry(account).or_default();
        match row.get::<_, String>(1)?.as_str() {
            IMAP => *imap = Some(server),
            SMTP => *smtp = Some(server),
            other => return Err(Error::Corrupt(format!("a server for an unknown protocol “{other}”"))),
        }
    }
    halves
        .into_iter()
        .map(|(account, halves)| match halves {
            (Some(imap), Some(smtp)) => Ok((account, Servers { imap, smtp })),
            _ => Err(Error::Corrupt("an account with only one of its servers".into())),
        })
        .collect()
}

/// Every message with the id it was given, with its filings, addresses and attachments.
fn messages(connection: &Connection) -> Result<Vec<(MessageId, NewMessage)>, Error> {
    let mut messages = Vec::new();
    let mut statement = connection.prepare(
        "SELECT id, account, subject, preview, received, flags, message_id, in_reply_to, refs, thread_hint,
             unlisted_files, size, category, list_id, files_read
         FROM message ORDER BY id",
    )?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let message = NewMessage {
            account: AccountId(id(row.get(1)?)?),
            subject: row.get(2)?,
            preview: row.get(3)?,
            received: timestamp(row.get(4)?)?,
            flags: flags(row.get(5)?)?,
            message_id: row.get(6)?,
            in_reply_to: row.get(7)?,
            references: items(&row.get::<_, String>(8)?)?,
            thread_hint: row.get(9)?,
            size: row.get::<_, Option<i64>>(11)?.and_then(|size| u64::try_from(size).ok()),
            category: tagged(&row.get::<_, String>(12)?)?,
            list_id: row.get(13)?,
            attachments: match (row.get(10)?, row.get(14)?) {
                (Some(files), _) => Attachments::Unlisted { files },
                (None, true) => Attachments::Read(Vec::new()),
                (None, false) => Attachments::Listed(Vec::new()),
            },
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
        let (Attachments::Listed(listed) | Attachments::Read(listed)) = &mut messages[place].1.attachments else {
            return Err(Error::Corrupt("an attachment of a message whose files aren’t listed".into()));
        };
        let attachment = Attachment {
            part: row.get(1)?,
            name: row.get(2)?,
            sent_as: row.get(3)?,
            mime_type: row.get(4)?,
            size: id(row.get(5)?)?,
            content_id: row.get(6)?,
            inline: row.get(7)?,
        };
        listed.push(attachment);
    }
    Ok(messages)
}

/// Each synced message's copy on its server, with the mailboxes the server files it in.
fn servers(connection: &Connection) -> Result<Vec<(MessageId, ServerCopy)>, Error> {
    let mut copies = Vec::new();
    let mut statement =
        connection.prepare("SELECT message, name, flags, wording, version FROM server_copy ORDER BY message")?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let copy = ServerCopy {
            reference: RemoteRef::new(row.get::<_, String>(1)?),
            mailboxes: Vec::new(),
            flags: flags(row.get(2)?)?,
            wording: row.get::<_, Option<String>>(3)?.map(Wording::new),
            version: row.get::<_, Option<String>>(4)?.map(DraftVersion::new),
        };
        copies.push((MessageId(id(row.get(0)?)?), copy));
    }
    let places = places(copies.iter().map(|(id, _)| *id));

    let mut statement = connection.prepare("SELECT message, mailbox FROM server_filed ORDER BY message, mailbox")?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let place = place(&places, MessageId(id(row.get(0)?)?), "a server's filing")?;
        copies[place].1.mailboxes.push(MailboxId(id(row.get(1)?)?));
    }
    Ok(copies)
}

/// How far each scope of each account's server has been read.
fn progress(connection: &Connection) -> Result<Vec<(AccountId, SyncScope, Progress)>, Error> {
    let mut statement = connection
        .prepare("SELECT account, scope, cursor, reached_end, new_since FROM sync_progress ORDER BY account, scope")?;
    let mut rows = statement.query([])?;
    let mut progress = Vec::new();
    while let Some(row) = rows.next()? {
        let cursor = row.get::<_, Option<String>>(2)?.map(SyncCursor::new);
        let new_since = row.get::<_, Option<i64>>(4)?.map(timestamp).transpose()?;
        let read = Progress { cursor, reached_end: row.get(3)?, new_since };
        progress.push((AccountId(id(row.get(0)?)?), scope_of(&row.get::<_, String>(1)?)?, read));
    }
    Ok(progress)
}

/// The signature Ore placed in a draft, `block` with `after` bytes of its text after it; none in a
/// draft taken up from elsewhere.
pub(crate) fn signature(block: Option<String>, after: Option<i64>) -> Result<Option<Signature>, Error> {
    let (Some(block), Some(after)) = (block, after) else { return Ok(None) };
    let after = usize::try_from(after).map_err(|_| Error::Corrupt(format!("a signature {after} bytes up")))?;
    Ok(Some(Signature { block, after }))
}

/// Each draft written here with the message it is filed as, and its files' bytes: drafts are few,
/// and each is ready to send as it stands. A file whose bytes an earlier Ore lost, the draft's
/// account having been removed as it moved to another, is left out: all the mail there is isn't
/// refused for one file of one draft.
fn drafts(connection: &Connection) -> Result<Vec<(MessageId, Draft)>, Error> {
    let mut drafts = Vec::new();
    let mut statement = connection.prepare(
        "SELECT d.message, m.account, d.id, d.sender, d.recipients_to, d.recipients_cc, d.recipients_bcc, d.subject,
             d.text, d.in_reply_to, d.refs, d.signature, d.signature_after, d.enclosure, d.formatting
         FROM draft d JOIN message m ON m.id = d.message ORDER BY d.message",
    )?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let draft = Draft {
            id: DraftId::new(row.get::<_, String>(2)?),
            account: AccountId(id(row.get(1)?)?),
            from: row.get(3)?,
            to: row.get(4)?,
            cc: row.get(5)?,
            bcc: row.get(6)?,
            subject: row.get(7)?,
            text: row.get(8)?,
            formatting: formattings::read(row.get(14)?)?,
            pictures: Vec::new(),
            files: Vec::new(),
            in_reply_to: row.get(9)?,
            references: items(&row.get::<_, String>(10)?)?,
            signature: signature(row.get(11)?, row.get(12)?)?,
            enclosure: enclosures::read(row.get(13)?)?,
        };
        drafts.push((MessageId(id(row.get(0)?)?), draft));
    }
    let places = places(drafts.iter().map(|(id, _)| *id));
    for (holder, image) in enclosures::load_pictures(connection, Pictures::Draft)? {
        let place = place(&places, MessageId(id(holder)?), "a picture of a draft")?;
        if let Some(enclosure) = &mut drafts[place].1.enclosure {
            enclosure.images.push(image);
        }
    }
    for (holder, picture) in pictures::load(connection, Holder::Draft)? {
        let place = place(&places, MessageId(id(holder)?), "a picture set in a draft")?;
        drafts[place].1.pictures.push(picture);
    }

    let mut statement = connection.prepare(
        "SELECT a.message, coalesce(a.given_name, a.name), a.mime_type, f.data
         FROM attachment a JOIN draft d ON d.message = a.message
             LEFT JOIN file f ON f.message = a.message AND f.part = a.part
         ORDER BY a.message, a.position",
    )?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let place = place(&places, MessageId(id(row.get(0)?)?), "a draft's file")?;
        let Some(data) = row.get::<_, Option<Vec<u8>>>(3)? else { continue };
        let file = OutgoingAttachment { name: row.get(1)?, mime_type: row.get(2)?, data: Arc::from(data) };
        drafts[place].1.files.push(file);
    }
    Ok(drafts)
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

pub(crate) fn without_bodies(connection: &Connection, messages: &[MessageId]) -> Result<Vec<MessageId>, Error> {
    let mut saved = connection.prepare_cached("SELECT EXISTS (SELECT 1 FROM body WHERE message = ?1)")?;
    let mut without = Vec::new();
    for &message in messages {
        if !saved.query_row([key(message.0)?], |row| row.get::<_, bool>(0))? {
            without.push(message);
        }
    }
    Ok(without)
}

pub(crate) fn body(connection: &Connection, message: MessageId) -> Result<Option<Body>, Error> {
    let message = key(message.0)?;
    let body = connection
        .prepare_cached("SELECT text, html, plain, unsubscribe_by, unsubscribe FROM body WHERE message = ?1")?
        .query_row([message], |row| {
            let body = Body { text: row.get(0)?, html: row.get(1)?, plain: row.get(2)?, ..Body::default() };
            Ok((body, row.get::<_, Option<String>>(3)?, row.get::<_, Option<String>>(4)?))
        })
        .optional()?;
    let Some((mut body, by, link)) = body else {
        return Ok(None);
    };
    body.unsubscribe = crate::codec::unsubscribe_of(by, link)?;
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
pub(crate) fn places<K: Hash + Eq>(keys: impl Iterator<Item = K>) -> HashMap<K, usize> {
    keys.enumerate().map(|(place, key)| (key, place)).collect()
}

/// The place of the record `key` names, for a row (`what`) that belongs to it.
pub(crate) fn place<K: Hash + Eq + std::fmt::Debug>(
    places: &HashMap<K, usize>,
    key: K,
    what: &str,
) -> Result<usize, Error> {
    places.get(&key).copied().ok_or_else(|| Error::Corrupt(format!("{what} of {key:?}, which isn't there")))
}
