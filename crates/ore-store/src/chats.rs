//! The person's chats with the assistant ([`ore_ai::KeptChat`]), kept beside the mail they are
//! about. What a chat reads and what was asked and answered in it is JSON in one column
//! ([`crate::json`]); the accounts whose mail it read are rows of their own, for the chat to be
//! forgotten with any of them ([`forget_of`]): an answer may say what their mail says.

use ore_ai::{ChatChange, KeptChat, KeptExchange, Source};
use ore_core::{AccountId, Address, MessageId};
use rusqlite::{Connection, Transaction, params};
use serde_json::Value;

use crate::Error;
use crate::codec::{id, key};
use crate::json::{self, Fields, Object};

/// Every chat kept, in the order of their numbers.
pub(crate) fn load(connection: &Connection) -> Result<Vec<KeptChat>, Error> {
    let mut read = connection.prepare("SELECT account FROM chat_account WHERE chat = ?1 ORDER BY account")?;
    let mut chats = connection.prepare("SELECT id, kept FROM chat ORDER BY id")?;
    let mut rows = chats.query([])?;
    let mut kept = Vec::new();
    while let Some(row) = rows.next()? {
        let chat: i64 = row.get(0)?;
        let accounts = read
            .query_map([chat], |row| row.get::<_, i64>(0))?
            .map(|account| Ok(AccountId(id(account?)?)))
            .collect::<Result<Vec<AccountId>, Error>>()?;
        kept.push(chat_of(id(chat)?, accounts, &json::parse(&row.get::<_, String>(1)?, "chat")?)?);
    }
    Ok(kept)
}

/// Writes what became of the chats: each kept in place of what was under its number, or forgotten.
pub(crate) fn save(tx: &Transaction<'_>, changes: &[ChatChange]) -> Result<(), Error> {
    for change in changes {
        match change {
            ChatChange::Keep(chat) => keep(tx, chat)?,
            ChatChange::Forget(chat) => {
                // The accounts it read go with it.
                tx.prepare_cached("DELETE FROM chat WHERE id = ?1")?.execute([key(*chat)?])?;
            }
        }
    }
    Ok(())
}

fn keep(tx: &Transaction<'_>, chat: &KeptChat) -> Result<(), Error> {
    let id = key(chat.id)?;
    tx.prepare_cached("INSERT INTO chat (id, kept) VALUES (?1, ?2) ON CONFLICT (id) DO UPDATE SET kept = ?2")?
        .execute(params![id, json::text(&self::chat(chat))])?;
    tx.prepare_cached("DELETE FROM chat_account WHERE chat = ?1")?.execute([id])?;
    for account in &chat.accounts {
        tx.prepare_cached("INSERT OR IGNORE INTO chat_account (chat, account) VALUES (?1, ?2)")?
            .execute(params![id, key(account.0)?])?;
    }
    Ok(())
}

/// Forgets the chats that read mail of `account`, which is being removed.
pub(crate) fn forget_of(tx: &Transaction<'_>, account: AccountId) -> Result<(), Error> {
    tx.prepare_cached("DELETE FROM chat WHERE id IN (SELECT chat FROM chat_account WHERE account = ?1)")?
        .execute([key(account.0)?])?;
    Ok(())
}

/// Forgets every chat.
pub(crate) fn clear(connection: &Connection) -> Result<(), Error> {
    connection.execute("DELETE FROM chat", [])?;
    Ok(())
}

/// A chat but its number and the accounts it read, which are columns of their own.
fn chat(chat: &KeptChat) -> Value {
    Object::new()
        .some("about", chat.about.as_ref().map(source))
        .list("added", &chat.added, source)
        .list("numbers", chat.numbers.messages(), message)
        .list("exchanges", &chat.exchanges, exchange)
        .done()
}

fn chat_of(id: u64, accounts: Vec<AccountId>, value: &Value) -> Result<KeptChat, Error> {
    let fields = Fields::of(value, "chat")?;
    Ok(KeptChat {
        id,
        about: fields.some("about", source_of)?,
        added: fields.list("added", source_of)?,
        numbers: fields.list("numbers", message_of)?.into_iter().collect(),
        accounts,
        exchanges: fields.list("exchanges", exchange_of)?,
    })
}

fn source(source: &Source) -> Value {
    match source {
        Source::Conversation(open) => Object::of_type("conversation").put("message", message(open)).done(),
        Source::Messages { title, messages } => {
            Object::of_type("messages").text("title", title).list("messages", messages, message).done()
        }
        Source::Person(person) => {
            Object::of_type("person").text("name", &person.name).text("email", &person.email).done()
        }
        Source::Search(query) => Object::of_type("search").text("query", query).done(),
        Source::File { message: of, part } => {
            Object::of_type("file").put("message", message(of)).text("part", part).done()
        }
    }
}

fn source_of(value: &Value) -> Result<Source, Error> {
    let fields = Fields::of(value, "chat’s mail")?;
    Ok(match fields.kind()? {
        "conversation" => Source::Conversation(fields.required("message", message_of)?),
        "messages" => Source::Messages { title: fields.text("title")?, messages: fields.list("messages", message_of)? },
        "person" => Source::Person(Address { name: fields.text("name")?, email: fields.text("email")? }),
        "search" => Source::Search(fields.text("query")?),
        "file" => Source::File { message: fields.required("message", message_of)?, part: fields.text("part")? },
        kind => return Err(fields.unknown(kind)),
    })
}

fn message(message: &MessageId) -> Value {
    Value::from(message.0)
}

fn message_of(value: &Value) -> Result<MessageId, Error> {
    value.as_u64().map(MessageId).ok_or_else(|| Error::Corrupt(format!("a message’s number {value}")))
}

fn exchange(exchange: &KeptExchange) -> Value {
    Object::new()
        .text("question", &exchange.question)
        .text("answer", &exchange.answer)
        .number("left_out", u64::try_from(exchange.left_out).unwrap_or(u64::MAX))
        .put("at", json::moment(exchange.at))
        .done()
}

fn exchange_of(value: &Value) -> Result<KeptExchange, Error> {
    let fields = Fields::of(value, "chat’s question")?;
    Ok(KeptExchange {
        question: fields.text("question")?,
        answer: fields.text("answer")?,
        left_out: fields.number("left_out")?,
        at: fields.required("at", json::moment_of)?,
    })
}

#[cfg(test)]
mod tests;
