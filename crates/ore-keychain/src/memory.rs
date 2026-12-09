//! Secrets kept in memory only: for the demo accounts and the scenes, which must never reach
//! the person's own credential store, and for tests.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use ore_core::{AccountId, Secret};

use crate::{Error, Keychain};

/// A keychain that forgets everything when it is dropped.
#[derive(Debug, Default)]
pub struct MemoryKeychain {
    secrets: Mutex<HashMap<AccountId, Secret>>,
}

impl MemoryKeychain {
    pub fn new() -> Self {
        Self::default()
    }

    fn secrets(&self) -> std::sync::MutexGuard<'_, HashMap<AccountId, Secret>> {
        self.secrets.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Keychain for MemoryKeychain {
    fn read(&self, account: AccountId) -> Result<Option<Secret>, Error> {
        Ok(self.secrets().get(&account).cloned())
    }

    fn write(&self, account: AccountId, secret: &Secret) -> Result<(), Error> {
        self.secrets().insert(account, secret.clone());
        Ok(())
    }

    fn delete(&self, account: AccountId) -> Result<(), Error> {
        self.secrets().remove(&account);
        Ok(())
    }

    fn replace(&self, account: AccountId, secret: &Secret) -> Result<bool, Error> {
        let mut secrets = self.secrets();
        let Some(kept) = secrets.get_mut(&account) else { return Ok(false) };
        *kept = secret.clone();
        Ok(true)
    }
}
