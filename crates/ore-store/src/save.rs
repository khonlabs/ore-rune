//! Writing the store's changes, each record as it now stands. A record is updated where it is,
//! never deleted and made again, so what hangs off it (a message's body, a mailbox's filings)
//! stays, and nothing it holds already is written again ([`rows`](crate::rows)): a list inside a record
//! (a message's addresses, an account's aliases) is written afresh only where it changed. What went is
//! taken out first, but for an account: one removed goes with all it still holds once the messages that
//! left it are written, and leaves a scrub owed. What search reads of a message follows it: its preview
//! until its body comes, then its body. A file is written once it comes, and goes with its message or its
//! part, or as its message's body is forgotten. A draft is written with the message it is filed as, and
//! goes when that is no draft any more; a server's copy of a message likewise, when the message is known
//! here alone. How far a scope was read is written with the messages that read brought, in the same
//! transaction. The outbox is written as [`outbox`](crate::outbox) says, and what each server is yet to be
//! asked as [`requests`](crate::requests) does, and the secrets to forget as [`secrets`](crate::secrets)
//! does.

use std::collections::BTreeSet;

use ore_core::{
    AccountId, AccountRecord, Address, Attachments, Body, Changes, Draft, MailboxId, Message, Progress, ServerCopy,
    SyncScope,
};
use rusqlite::types::ValueRef::{self, Integer};
use rusqlite::{OptionalExtension, Transaction, params};

use crate::codec::{Field, IMAP, SMTP, Tagged, key, list, micros, provider_tag, scope};
use crate::drafts::{self, Holder};
use crate::rows::{put, put_list, remove};
use crate::{Error, chats, deeds, filters, mutes, outbox, requests, scrub, search, secrets, snoozes, sorted};

pub(crate) fn changes(tx: &Transaction<'_>, changes: &Changes) -> Result<(), Error> {
    // The messages of which search is to read something else than it did, or nothing any more.
    let mut read_anew = BTreeSet::new();
    // What went goes first: a draft filed anew is written under the id the message it left had.
    for id in changes.removed() {
        let id = key(id.0)?;
        remove(tx, "message", &[("id", &id)])?;
        read_anew.insert(id);
    }
    for record in changes.accounts() {
        account(tx, record)?;
    }
    for record in changes.messages() {
        let id = key(record.id.0)?;
        if !is_read_the_same(tx, id, &record.preview)? {
            read_anew.insert(id);
        }
        message(tx, id, record)?;
        filings(tx, "filed", id, &record.mailboxes)?;
        addresses(tx, id, record)?;
        attachments(tx, id, record, changes.draft(record.id))?;
        draft(tx, id, changes.draft(record.id))?;
        server_copy(tx, id, changes.server_copy(record.id))?;
    }
    for id in changes.removed_accounts() {
        // Its aliases, mailboxes, messages and outbox go with it, and all that hangs off those. Its
        // messages are among those removed too, which takes their text out of search. So do the
        // chats that read its mail. It goes once the messages are written: a draft that moved to
        // another account is that one's by then, and stays with its files.
        chats::forget_of(tx, id)?;
        remove(tx, "account", &[("id", &key(id.0)?)])?;
        scrub::owe(tx)?;
    }
    if let Some(last) = changes.last_mailbox() {
        put(tx, "last_mailbox", &[("only", &1)], &[("id", &key(last.0)?)])?;
    }
    if let Some(last) = changes.last_message() {
        put(tx, "last_message", &[("only", &1)], &[("id", &key(last.0)?)])?;
    }
    for id in changes.forgotten_bodies() {
        // With the pictures it shows.
        let id = key(id.0)?;
        remove(tx, "body", &[("message", &id)])?;
        remove(tx, "file", &[("message", &id)])?;
        read_anew.insert(id);
    }
    for (id, came) in changes.bodies() {
        let id = key(id.0)?;
        body(tx, id, came)?;
        read_anew.insert(id);
    }
    outbox::save(tx, changes)?;
    requests::save(tx, changes)?;
    snoozes::save(tx, changes)?;
    mutes::save(tx, changes)?;
    deeds::save(tx, changes)?;
    secrets::save(tx, changes)?;
    for (account, read, progress) in changes.progress() {
        self::progress(tx, account, read, progress)?;
    }
    for (account, read) in changes.removed_progress() {
        remove(tx, "sync_progress", &[("account", &key(account.0)?), ("scope", &scope(read))])?;
    }
    for (id, part, data) in changes.files() {
        put(tx, "file", &[("message", &key(id.0)?), ("part", &part)], &[("data", &data)])?;
    }
    search::read_anew(tx, &read_anew)
}

fn account(tx: &Transaction<'_>, record: &AccountRecord) -> Result<(), Error> {
    let account = &record.account;
    let id = key(account.id.0)?;
    put(
        tx,
        "account",
        &[("id", &id)],
        &[
            ("position", &(record.position as i64)),
            ("provider", &provider_tag(&account.provider)),
            ("organization", &account.organization.tag()),
            ("email", &account.email),
            ("display_name", &account.display_name),
            ("nickname", &account.nickname),
            ("signature", &account.signature),
            ("filters", &filters::column(&account.filters)),
            ("blocked", &list(&account.blocked)),
            ("sorted", &sorted::column(&account.sorted)),
        ],
    )?;

    let aliases: Vec<_> = account
        .aliases
        .iter()
        .enumerate()
        .map(|(position, a)| {
            [
                Integer(position as i64),
                a.email.as_str().into(),
                a.name.as_str().into(),
                a.reply_to.as_str().into(),
                Integer(a.is_own.into()),
            ]
        })
        .collect();
    put_list(tx, "alias", ("account", id), ["position", "email", "name", "reply_to", "is_own"], &aliases)?;

    let servers: Vec<_> = account
        .provider
        .servers()
        .into_iter()
        .flat_map(|servers| [(IMAP, &servers.imap), (SMTP, &servers.smtp)])
        .map(|(protocol, s)| {
            let (host, port) = (s.host.as_str().into(), Integer(s.port.into()));
            [protocol.into(), host, port, s.security.tag().into(), s.username.as_str().into()]
        })
        .collect();
    put_list(tx, "account_server", ("account", id), ["protocol", "host", "port", "security", "username"], &servers)?;

    // Mailboxes it no longer has go, with their filings; the rest are updated where they are.
    let kept: Vec<i64> = record.mailboxes.iter().map(|m| key(m.id.0)).collect::<Result<_, _>>()?;
    let held: Vec<i64> = tx
        .prepare_cached("SELECT id FROM mailbox WHERE account = ?1")?
        .query_map([id], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    for gone in held.iter().filter(|mailbox| !kept.contains(mailbox)) {
        remove(tx, "mailbox", &[("id", gone)])?;
    }
    for m in &record.mailboxes {
        put(
            tx,
            "mailbox",
            &[("id", &key(m.id.0)?)],
            &[
                ("account", &id),
                ("role", &m.role.tag()),
                ("name", &m.name),
                ("path", &list(&m.path)),
                ("remote", &m.remote.as_ref().map(|remote| remote.as_str())),
                ("within", &m.within.map(|within| within.tag())),
            ],
        )?;
    }
    Ok(())
}

/// Whether search has read all there is to read of message `id`, whose preview is now `preview`: it had
/// that preview, or has a body to be read instead.
fn is_read_the_same(tx: &Transaction<'_>, id: i64, preview: &str) -> Result<bool, Error> {
    let same = tx
        .prepare_cached(
            "SELECT preview = ?2 OR EXISTS (SELECT 1 FROM body WHERE message = ?1) FROM message WHERE id = ?1",
        )?
        .query_row(params![id, preview], |row| row.get(0))
        .optional()?;
    Ok(same.unwrap_or(false))
}

fn message(tx: &Transaction<'_>, id: i64, message: &Message) -> Result<(), Error> {
    put(
        tx,
        "message",
        &[("id", &id)],
        &[
            ("account", &key(message.account.0)?),
            ("subject", &message.subject),
            ("preview", &message.preview),
            ("received", &micros(message.received)),
            ("flags", &message.flags.bits()),
            ("message_id", &message.message_id),
            ("in_reply_to", &message.in_reply_to),
            ("refs", &list(&message.references)),
            ("thread_hint", &message.thread_hint),
            ("unlisted_files", &unlisted_files(&message.attachments)),
            // No message is as large as SQLite's largest integer; one said to be is a size not known.
            ("size", &message.size.and_then(|size| i64::try_from(size).ok())),
            ("category", &message.category.tag()),
            ("list_id", &message.list_id),
            ("files_read", &matches!(message.attachments, Attachments::Read(_))),
        ],
    )
}

/// What the message table keeps of `attachments` beside the attachment table: whether the message
/// carries files, while they aren't listed.
fn unlisted_files(attachments: &Attachments) -> Option<bool> {
    match attachments {
        Attachments::Listed(_) | Attachments::Read(_) => None,
        Attachments::Unlisted { files } => Some(*files),
    }
}

/// The mailboxes that message `id` is filed in, as `table` keeps them: here, or on its server.
fn filings(tx: &Transaction<'_>, table: &str, id: i64, mailboxes: &[MailboxId]) -> Result<(), Error> {
    let mut mailboxes: Vec<_> = mailboxes.iter().map(|id| Ok([Integer(key(id.0)?)])).collect::<Result<_, Error>>()?;
    mailboxes.sort_unstable_by_key(|[mailbox]| mailbox.as_i64().ok());
    put_list(tx, table, ("message", id), ["mailbox"], &mailboxes)?;
    Ok(())
}

fn addresses(tx: &Transaction<'_>, id: i64, message: &Message) -> Result<(), Error> {
    let fields: [(Field, &[Address]); 5] = [
        (Field::From, std::slice::from_ref(&message.from)),
        (Field::To, &message.to),
        (Field::Cc, &message.cc),
        (Field::Bcc, &message.bcc),
        (Field::ReplyTo, &message.reply_to),
    ];
    let mut list = Vec::new();
    for (field, addresses) in fields {
        for (position, a) in addresses.iter().enumerate() {
            list.push([
                Integer(field.code()),
                Integer(position as i64),
                a.name.as_str().into(),
                a.email.as_str().into(),
            ]);
        }
    }
    put_list(tx, "address", ("message", id), ["field", "position", "name", "email"], &list)?;
    Ok(())
}

/// The files message `id` lists, those of the `draft` it is filed for by the names the person gave them too.
fn attachments(tx: &Transaction<'_>, id: i64, message: &Message, draft: Option<&Draft>) -> Result<(), Error> {
    let mut list: Vec<[ValueRef<'_>; 9]> = Vec::new();
    for (position, a) in message.attachments.listed().iter().enumerate() {
        let given = draft.and_then(|draft| draft.files.get(position)).map(|file| file.name.as_str());
        list.push([
            Integer(position as i64),
            a.part.as_str().into(),
            a.name.as_str().into(),
            a.sent_as.as_deref().into(),
            a.mime_type.as_str().into(),
            Integer(key(a.size)?),
            a.content_id.as_deref().into(),
            Integer(a.inline.into()),
            given.filter(|given| *given != a.name).into(),
        ]);
    }
    let columns = ["position", "part", "name", "sent_as", "mime_type", "size", "content_id", "inline", "given_name"];
    if put_list(tx, "attachment", ("message", id), columns, &list)? {
        // A file goes with its part: a draft's file the person took off.
        tx.prepare_cached(
            "DELETE FROM file WHERE message = ?1 AND part NOT IN (SELECT part FROM attachment WHERE message = ?1)",
        )?
        .execute([id])?;
    }
    Ok(())
}

/// The draft that message `id` is filed for as it now stands, or none when it is no draft.
fn draft(tx: &Transaction<'_>, id: i64, draft: Option<&Draft>) -> Result<(), Error> {
    match draft {
        Some(draft) => drafts::save(tx, Holder::Drafts, id, draft, &[("id", &draft.id.as_str())]),
        None => remove(tx, "draft", &[("message", &id)]),
    }
}

/// Message `id`'s copy on its server as it now stands, or none when it is known here alone.
fn server_copy(tx: &Transaction<'_>, id: i64, copy: Option<&ServerCopy>) -> Result<(), Error> {
    let Some(copy) = copy else { return remove(tx, "server_copy", &[("message", &id)]) };
    put(
        tx,
        "server_copy",
        &[("message", &id)],
        &[
            ("name", &copy.reference.as_str()),
            ("flags", &copy.flags.bits()),
            ("wording", &copy.wording.as_ref().map(|wording| wording.as_str())),
            ("version", &copy.version.as_ref().map(|version| version.as_str())),
        ],
    )?;
    filings(tx, "server_filed", id, &copy.mailboxes)
}

/// How far `account`'s scope `read` has now been read.
fn progress(tx: &Transaction<'_>, account: AccountId, read: &SyncScope, progress: &Progress) -> Result<(), Error> {
    put(
        tx,
        "sync_progress",
        &[("account", &key(account.0)?), ("scope", &scope(read))],
        &[
            ("cursor", &progress.cursor.as_ref().map(|cursor| cursor.as_str())),
            ("reached_end", &progress.reached_end),
            ("new_since", &progress.new_since.map(micros)),
        ],
    )
}

/// Message `id`'s body, with the pictures it shows.
fn body(tx: &Transaction<'_>, id: i64, body: &Body) -> Result<(), Error> {
    let (by, link) = body.unsubscribe.as_ref().map(crate::codec::unsubscribe).unzip();
    put(
        tx,
        "body",
        &[("message", &id)],
        &[
            ("text", &body.text),
            ("html", &body.html),
            ("plain", &body.plain),
            ("unsubscribe_by", &by),
            ("unsubscribe", &link),
        ],
    )?;
    drafts::put_pictures(tx, "inline_image", id, &body.images)
}
