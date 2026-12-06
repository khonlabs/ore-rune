//! The password an account signs in to its servers with, read from the system's credential store
//! each time a connection signs in: a password changed there is the one the next connection uses,
//! and none is kept in memory between connections.

use std::sync::Arc;

use ore_core::{AccountId, ServerError};
use ore_keychain::{Keychain, Secret};

/// Where an account's password is kept.
#[derive(Clone)]
pub struct Credentials {
    keychain: Arc<dyn Keychain>,
    account: AccountId,
}

impl Credentials {
    pub fn new(keychain: Arc<dyn Keychain>, account: AccountId) -> Self {
        Self { keychain, account }
    }

    /// The account's password as kept now. None kept is [`ServerError::NoCredentials`]; a store
    /// Ore can't reach or isn't let into stops everything until it can be read again.
    pub(crate) fn password(&self) -> Result<Secret, ServerError> {
        match self.keychain.read(self.account) {
            Ok(Some(password)) => Ok(password),
            Ok(None) => Err(ServerError::NoCredentials),
            Err(error) => Err(ServerError::Unavailable(error.to_string())),
        }
    }
}
