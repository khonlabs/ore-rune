//! Writing the store's changes, each record as it now stands. A record is updated where it is,
//! never deleted and made again, so what hangs off it (a message's body, a mailbox's filings)
//! stays; the lists inside a record (a message's addresses, an account's aliases) are written
//! afresh. What went is taken out first, but for an account: one removed goes with all it still
//! holds once the messages that left it are written, and leaves a scrub owed. What search reads of
//! a message follows it: its preview until its body comes, then its body. A file is written once it
//! comes, and goes with its message or its part, or as its message's body is forgotten. A draft is
//! written with the message it is filed as, and goes when that is no draft any more; a server's copy
//! of a message likewise, when the message is known here alone. How far a scope was read is written
//! with the messages that read brought, in the same transaction. The outbox is written as [`outbox`](crate::outbox) says, and what
//! each server is yet to be asked as [`requests`](crate::requests) does, and the secrets to forget
//! as [`secrets`](crate::secrets) does.

use ore_core::{
    AccountId, AccountRecord, Address, Attachments, Body, Changes, Draft, Message, MessageId, Progress, ServerCopy,
    SyncScope,
};
use rusqlite::{OptionalExtension, Transaction, params};

use crate::codec::{Field, IMAP, SMTP, Tagged, key, list, micros, provider_tag, scope};
use crate::enclosures::{self, Pictures};
use crate::pictures::{self, Holder};
use crate::{Error, chats, deeds, mutes, outbox, requests, scrub, search, secrets, snoozes};
use crate::{filters, formattings, sorted};

pub(crate) fn changes(tx: &Transaction<'_>, changes: &Changes) -> Result<(), Error> {
    // What went goes first: a draft filed anew is written under the id the message it left had.
    for id in changes.removed() {
        let id = key(id.0)?;
        tx.prepare_cached("DELETE FROM message WHERE id = ?1")?.execute([id])?;
        search::unindex(tx, id)?;
    }
    for record in changes.accounts() {
        account(tx, record)?;
    }
    for record in changes.messages() {
        message(tx, record)?;
        draft(tx, record.id, changes.draft(record.id))?;
        server_copy(tx, record.id, changes.server_copy(record.id))?;
    }
    for id in changes.removed_accounts() {
        // Its aliases, mailboxes, messages and outbox go with it, and all that hangs off those. Its
        // messages are among those removed too, which takes their text out of search. So do the
        // chats that read its mail. It goes once the messages are written: a draft that moved to
        // another account is that one's by then, and stays with its files.
        chats::forget_of(tx, id)?;
        tx.prepare_cached("DELETE FROM account WHERE id = ?1")?.execute([key(id.0)?])?;
        scrub::owe(tx)?;
    }
    if let Some(last) = changes.last_mailbox() {
        last_given(tx, "last_mailbox", last.0)?;
    }
    if let Some(last) = changes.last_message() {
        last_given(tx, "last_message", last.0)?;
    }
    for id in changes.forgotten_bodies() {
        forget_body(tx, id)?;
    }
    for (id, record) in changes.bodies() {
        body(tx, id, record)?;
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
        tx.prepare_cached("DELETE FROM sync_progress WHERE account = ?1 AND scope = ?2")?
            .execute(params![key(account.0)?, scope(read)])?;
    }
    for (id, part, data) in changes.files() {
        tx.prepare_cached(
            "INSERT INTO file (message, part, data) VALUES (?1, ?2, ?3)
             ON CONFLICT (message, part) DO UPDATE SET data = ?3",
        )?
        .execute(params![key(id.0)?, part, data])?;
    }
    Ok(())
}

/// Keeps `last`, the last id given, in `table`.
fn last_given(tx: &Transaction<'_>, table: &str, last: u64) -> Result<(), Error> {
    let keep = format!("INSERT INTO {table} (only, id) VALUES (1, ?1) ON CONFLICT (only) DO UPDATE SET id = ?1");
    tx.prepare_cached(&keep)?.execute([key(last)?])?;
    Ok(())
}

fn account(tx: &Transaction<'_>, record: &AccountRecord) -> Result<(), Error> {
    let account = &record.account;
    let id = key(account.id.0)?;
    tx.prepare_cached(
        "INSERT INTO account (id, position, provider, organization, email, display_name, nickname, signature,
             filters, blocked, sorted)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
         ON CONFLICT (id) DO UPDATE SET position = ?2, provider = ?3, organization = ?4, email = ?5,
             display_name = ?6, nickname = ?7, signature = ?8, filters = ?9, blocked = ?10, sorted = ?11",
    )?
    .execute(params![
        id,
        key(record.position as u64)?,
        provider_tag(&account.provider),
        account.organization.tag(),
        account.email,
        account.display_name,
        account.nickname,
        account.signature,
        filters::column(&account.filters),
        list(&account.blocked),
        sorted::column(&account.sorted),
    ])?;

    tx.prepare_cached("DELETE FROM alias WHERE account = ?1")?.execute([id])?;
    let mut alias = tx.prepare_cached(
        "INSERT INTO alias (account, position, email, name, reply_to, is_own) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
    )?;
    for (position, a) in account.aliases.iter().enumerate() {
        alias.execute(params![id, key(position as u64)?, a.email, a.name, a.reply_to, a.is_own])?;
    }

    tx.prepare_cached("DELETE FROM account_server WHERE account = ?1")?.execute([id])?;
    if let Some(servers) = account.provider.servers() {
        let mut server = tx.prepare_cached(
            "INSERT INTO account_server (account, protocol, host, port, security, username)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        )?;
        for (protocol, s) in [(IMAP, &servers.imap), (SMTP, &servers.smtp)] {
            server.execute(params![id, protocol, s.host, s.port, s.security.tag(), s.username])?;
        }
    }

    // Mailboxes it no longer has go, with their filings; the rest are updated where they are.
    let kept: Vec<i64> = record.mailboxes.iter().map(|m| key(m.id.0)).collect::<Result<_, _>>()?;
    let held: Vec<i64> = tx
        .prepare_cached("SELECT id FROM mailbox WHERE account = ?1")?
        .query_map([id], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    for gone in held.into_iter().filter(|mailbox| !kept.contains(mailbox)) {
        tx.prepare_cached("DELETE FROM mailbox WHERE id = ?1")?.execute([gone])?;
    }
    let mut mailbox = tx.prepare_cached(
        "INSERT INTO mailbox (id, account, role, name, path, remote, within) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT (id) DO UPDATE SET account = ?2, role = ?3, name = ?4, path = ?5, remote = ?6, within = ?7",
    )?;
    for m in &record.mailboxes {
        let remote = m.remote.as_ref().map(|remote| remote.as_str());
        let within = m.within.map(|within| within.tag());
        mailbox.execute(params![key(m.id.0)?, id, m.role.tag(), m.name, list(&m.path), remote, within])?;
    }
    Ok(())
}

/// What the message table keeps of `attachments` beside the attachment table: whether the message
/// carries files, while they aren't listed.
fn unlisted_files(attachments: &Attachments) -> Option<bool> {
    match attachments {
        Attachments::Listed(_) | Attachments::Read(_) => None,
        Attachments::Unlisted { files } => Some(*files),
    }
}

fn message(tx: &Transaction<'_>, message: &Message) -> Result<(), Error> {
    let id = key(message.id.0)?;
    let preview: Option<String> =
        tx.prepare_cached("SELECT preview FROM message WHERE id = ?1")?.query_row([id], |row| row.get(0)).optional()?;
    tx.prepare_cached(
        "INSERT INTO message (id, account, subject, preview, received, flags, message_id, in_reply_to, refs,
             thread_hint, unlisted_files, size, category, list_id, files_read)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
         ON CONFLICT (id) DO UPDATE SET account = ?2, subject = ?3, preview = ?4, received = ?5, flags = ?6,
             message_id = ?7, in_reply_to = ?8, refs = ?9, thread_hint = ?10, unlisted_files = ?11, size = ?12,
             category = ?13, list_id = ?14, files_read = ?15",
    )?
    .execute(params![
        id,
        key(message.account.0)?,
        message.subject,
        message.preview,
        micros(message.received),
        message.flags.bits(),
        message.message_id,
        message.in_reply_to,
        list(&message.references),
        message.thread_hint,
        unlisted_files(&message.attachments),
        // No message is as large as SQLite's largest integer; one said to be is a size not known.
        message.size.and_then(|size| i64::try_from(size).ok()),
        message.category.tag(),
        message.list_id,
        matches!(message.attachments, Attachments::Read(_)),
    ])?;
    // Search reads a new preview, until there is a body to read instead.
    if preview.as_ref() != Some(&message.preview) {
        let has_body: bool = tx
            .prepare_cached("SELECT EXISTS (SELECT 1 FROM body WHERE message = ?1)")?
            .query_row([id], |row| row.get(0))?;
        if !has_body {
            search::index(tx, id, &message.preview)?;
        }
    }

    tx.prepare_cached("DELETE FROM filed WHERE message = ?1")?.execute([id])?;
    let mut filed = tx.prepare_cached("INSERT INTO filed (message, mailbox) VALUES (?1, ?2)")?;
    for mailbox in &message.mailboxes {
        filed.execute([id, key(mailbox.0)?])?;
    }

    tx.prepare_cached("DELETE FROM address WHERE message = ?1")?.execute([id])?;
    let fields: [(Field, &[Address]); 5] = [
        (Field::From, std::slice::from_ref(&message.from)),
        (Field::To, &message.to),
        (Field::Cc, &message.cc),
        (Field::Bcc, &message.bcc),
        (Field::ReplyTo, &message.reply_to),
    ];
    let mut address =
        tx.prepare_cached("INSERT INTO address (message, field, position, name, email) VALUES (?1, ?2, ?3, ?4, ?5)")?;
    for (field, addresses) in fields {
        for (position, a) in addresses.iter().enumerate() {
            address.execute(params![id, field.code(), key(position as u64)?, a.name, a.email])?;
        }
    }

    tx.prepare_cached("DELETE FROM attachment WHERE message = ?1")?.execute([id])?;
    let mut attachment = tx.prepare_cached(
        "INSERT INTO attachment (message, position, part, name, sent_as, mime_type, size, content_id, inline)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
    )?;
    for (position, a) in message.attachments.listed().iter().enumerate() {
        attachment.execute(params![
            id,
            key(position as u64)?,
            a.part,
            a.name,
            a.sent_as,
            a.mime_type,
            key(a.size)?,
            a.content_id,
            a.inline,
        ])?;
    }
    // A file goes with its part: a draft's file the person took off.
    tx.prepare_cached(
        "DELETE FROM file WHERE message = ?1 AND part NOT IN (SELECT part FROM attachment WHERE message = ?1)",
    )?
    .execute([id])?;
    Ok(())
}

/// `message`'s draft as it now stands, or none when it is no draft.
fn draft(tx: &Transaction<'_>, message: MessageId, draft: Option<&Draft>) -> Result<(), Error> {
    let id = key(message.0)?;
    let Some(draft) = draft else {
        tx.prepare_cached("DELETE FROM draft WHERE message = ?1")?.execute([id])?;
        return Ok(());
    };
    tx.prepare_cached(
        "INSERT INTO draft (message, id, sender, recipients_to, recipients_cc, recipients_bcc, subject, text,
             in_reply_to, refs, signature, signature_after, enclosure, formatting)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
         ON CONFLICT (message) DO UPDATE SET id = ?2, sender = ?3, recipients_to = ?4, recipients_cc = ?5,
             recipients_bcc = ?6, subject = ?7, text = ?8, in_reply_to = ?9, refs = ?10, signature = ?11,
             signature_after = ?12, enclosure = ?13, formatting = ?14",
    )?
    .execute(params![
        id,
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
        enclosures::column(draft.enclosure.as_ref()),
        formattings::column(&draft.formatting),
    ])?;
    // Its files are kept as the message's; the name one goes by there is not always its own.
    let mut given = tx.prepare_cached(
        "UPDATE attachment SET given_name = ?3 WHERE message = ?1 AND position = ?2 AND name IS NOT ?3",
    )?;
    for (position, file) in draft.files.iter().enumerate() {
        given.execute(params![id, key(position as u64)?, file.name])?;
    }
    enclosures::save_pictures(tx, Pictures::Draft, id, draft.enclosure.as_ref())?;
    pictures::save(tx, Holder::Draft, id, draft)
}

/// `message`'s copy on its server as it now stands, or none when it is known here alone.
fn server_copy(tx: &Transaction<'_>, message: MessageId, copy: Option<&ServerCopy>) -> Result<(), Error> {
    let id = key(message.0)?;
    let Some(copy) = copy else {
        tx.prepare_cached("DELETE FROM server_copy WHERE message = ?1")?.execute([id])?;
        return Ok(());
    };
    tx.prepare_cached(
        "INSERT INTO server_copy (message, name, flags, wording, version) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (message) DO UPDATE SET name = ?2, flags = ?3, wording = ?4, version = ?5",
    )?
    .execute(params![
        id,
        copy.reference.as_str(),
        copy.flags.bits(),
        copy.wording.as_ref().map(|wording| wording.as_str()),
        copy.version.as_ref().map(|version| version.as_str()),
    ])?;
    tx.prepare_cached("DELETE FROM server_filed WHERE message = ?1")?.execute([id])?;
    let mut filed = tx.prepare_cached("INSERT INTO server_filed (message, mailbox) VALUES (?1, ?2)")?;
    for mailbox in &copy.mailboxes {
        filed.execute([id, key(mailbox.0)?])?;
    }
    Ok(())
}

/// How far `account`'s scope `read` has now been read.
fn progress(tx: &Transaction<'_>, account: AccountId, read: &SyncScope, progress: &Progress) -> Result<(), Error> {
    tx.prepare_cached(
        "INSERT INTO sync_progress (account, scope, cursor, reached_end, new_since) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (account, scope) DO UPDATE SET cursor = ?3, reached_end = ?4, new_since = ?5",
    )?
    .execute(params![
        key(account.0)?,
        scope(read),
        progress.cursor.as_ref().map(|cursor| cursor.as_str()),
        progress.reached_end,
        progress.new_since.map(micros),
    ])?;
    Ok(())
}

/// Takes out `message`'s body, with the pictures it shows, and the bytes of its files: search reads
/// its preview again.
fn forget_body(tx: &Transaction<'_>, message: MessageId) -> Result<(), Error> {
    let id = key(message.0)?;
    tx.prepare_cached("DELETE FROM body WHERE message = ?1")?.execute([id])?;
    tx.prepare_cached("DELETE FROM file WHERE message = ?1")?.execute([id])?;
    if let Some(preview) = search::text(tx, message)? {
        search::index(tx, id, &preview)?;
    }
    Ok(())
}

fn body(tx: &Transaction<'_>, message: MessageId, body: &Body) -> Result<(), Error> {
    let id = key(message.0)?;
    let (by, link) = body.unsubscribe.as_ref().map(crate::codec::unsubscribe).unzip();
    tx.prepare_cached(
        "INSERT INTO body (message, text, html, plain, unsubscribe_by, unsubscribe) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT (message) DO UPDATE SET text = ?2, html = ?3, plain = ?4, unsubscribe_by = ?5, unsubscribe = ?6",
    )?
    .execute(params![id, body.text, body.html, body.plain, by, link])?;
    search::index(tx, id, &body.plain)?;

    tx.prepare_cached("DELETE FROM inline_image WHERE message = ?1")?.execute([id])?;
    let mut image = tx.prepare_cached(
        "INSERT INTO inline_image (message, position, content_id, mime_type, data) VALUES (?1, ?2, ?3, ?4, ?5)",
    )?;
    for (position, picture) in body.images.iter().enumerate() {
        image.execute(params![id, key(position as u64)?, picture.content_id, picture.mime_type, &picture.data[..]])?;
    }
    Ok(())
}
