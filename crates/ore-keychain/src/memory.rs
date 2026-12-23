//! Secrets kept in memory only: for the demo accounts and the scenes, which must never reach
//! the person's own credential store, and for tests.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use ore_core::{AccountId, Secret};

use crate::system::named;
use crate::{Error, Keychain, Vault};

/// A keychain that forgets everything when it is dropped. It keeps secrets by name, as the system
/// store does: an account's by its id.
#[derive(Debug, Default)]
pub struct MemoryKeychain {
    secrets: Mutex<HashMap<String, Secret>>,
}

impl MemoryKeychain {
    pub fn new() -> Self {
        Self::default()
    }

    fn secrets(&self) -> MutexGuard<'_, HashMap<String, Secret>> {
        self.secrets.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Keychain for MemoryKeychain {
    fn read(&self, account: AccountId) -> Result<Option<Secret>, Error> {
        self.secret(&named(account))
    }

    fn write(&self, account: AccountId, secret: &Secret) -> Result<(), Error> {
        self.keep(&named(account), secret)
    }

    fn delete(&self, account: AccountId) -> Result<(), Error> {
        self.forget(&named(account))
    }

    fn replace(&self, account: AccountId, old: &Secret, new: &Secret) -> Result<bool, Error> {
        let mut secrets = self.secrets();
        let Some(kept) = secrets.get_mut(&named(account)).filter(|kept| *kept == old) else { return Ok(false) };
        *kept = new.clone();
        Ok(true)
    }
}

impl Vault for MemoryKeychain {
    fn secret(&self, name: &str) -> Result<Option<Secret>, Error> {
        Ok(self.secrets().get(name).cloned())
    }

    fn keep(&self, name: &str, secret: &Secret) -> Result<(), Error> {
        self.secrets().insert(name.to_owned(), secret.clone());
        Ok(())
    }

    fn forget(&self, name: &str) -> Result<(), Error> {
        self.secrets().remove(name);
        Ok(())
    }
}
