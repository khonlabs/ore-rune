//! The accounts not here whose secret the system's credential store may still keep
//! ([`MailStore::secrets_to_forget`](ore_core::MailStore::secrets_to_forget)), kept beside the
//! mail and written with it: an account's removal and the listing of its secret go to the file
//! together, or neither does.

use ore_core::{AccountId, Changes};
use rusqlite::{Connection, Transaction};

use crate::Error;
use crate::codec::{id, key};

/// Lists the secrets `changes` list to forget, and lists those forgotten no more.
pub(crate) fn save(tx: &Transaction<'_>, changes: &Changes) -> Result<(), Error> {
    for account in changes.secrets_to_forget() {
        tx.prepare_cached("INSERT INTO secret_to_forget (account) VALUES (?1) ON CONFLICT DO NOTHING")?
            .execute([key(account.0)?])?;
    }
    for account in changes.secrets_forgotten() {
        tx.prepare_cached("DELETE FROM secret_to_forget WHERE account = ?1")?.execute([key(account.0)?])?;
    }
    Ok(())
}

/// The accounts whose secret is listed to forget.
pub(crate) fn load(connection: &Connection) -> Result<Vec<AccountId>, Error> {
    let mut statement = connection.prepare("SELECT account FROM secret_to_forget ORDER BY account")?;
    let mut rows = statement.query([])?;
    let mut accounts = Vec::new();
    while let Some(row) = rows.next()? {
        accounts.push(AccountId(id(row.get(0)?)?));
    }
    Ok(accounts)
}

#[cfg(test)]
mod tests;
