//! The accounts not here whose secret the system's credential store may still keep
//! ([`MailStore::secrets_to_forget`](ore_core::MailStore::secrets_to_forget)), kept beside the
//! mail and written with it: an account's removal and the listing of its secret go to the file
//! together, or neither does.

use ore_core::{AccountId, Changes};
use rusqlite::{Connection, Transaction};

use crate::codec::{id, key};
use crate::rows::{put, remove};
use crate::{Error, rows};

/// Lists the secrets `changes` list to forget, and lists those forgotten no more.
pub(crate) fn save(tx: &Transaction<'_>, changes: &Changes) -> Result<(), Error> {
    for account in changes.secrets_to_forget() {
        put(tx, "secret_to_forget", &[("account", &key(account.0)?)], &[])?;
    }
    for account in changes.secrets_forgotten() {
        remove(tx, "secret_to_forget", &[("account", &key(account.0)?)])?;
    }
    Ok(())
}

/// The accounts whose secret is listed to forget.
pub(crate) fn load(connection: &Connection) -> Result<Vec<AccountId>, Error> {
    let listed = "SELECT account FROM secret_to_forget ORDER BY account";
    rows::read(connection, listed, |row| Ok(AccountId(id(row.get(0)?)?)))
}

#[cfg(test)]
mod tests;
