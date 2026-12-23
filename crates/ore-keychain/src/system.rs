//! The system's credential store, through keyring-core and the store native to each desktop.
//! Each secret is a generic password under the keychain's service, named by its account's id, or
//! by the name a [`Vault`] keeps it as.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use keyring_core::{CredentialStore, Entry, Error as Refusal};
use ore_core::{AccountId, Secret};
use zeroize::Zeroizing;

use crate::{Error, Keychain, Vault};

/// What reaches a credential store: this computer's, or one a test stands up.
type Open = Box<dyn Fn() -> keyring_core::Result<Arc<CredentialStore>> + Send + Sync>;

/// The secrets Ore keeps in this computer's credential store.
pub struct SystemKeychain {
    service: String,
    open: Open,
    /// The store, once reached. Until then each call tries again: the Secret Service can start
    /// after Ore does.
    store: Mutex<Option<Arc<CredentialStore>>>,
    /// Held while a secret is kept or forgotten, for a replacement never to bring back one
    /// forgotten meanwhile, nor take the place of one given meanwhile.
    changing: Mutex<()>,
}

impl SystemKeychain {
    /// The secrets kept under `service`, Ore's own name in the store. Nothing is reached until
    /// the first secret is asked for.
    pub fn new(service: impl Into<String>) -> Self {
        Self::with(service, Box::new(platform))
    }

    pub(crate) fn with(service: impl Into<String>, open: Open) -> Self {
        Self { service: service.into(), open, store: Mutex::new(None), changing: Mutex::new(()) }
    }

    /// The secret kept as `name`.
    fn get(&self, name: &str) -> Result<Option<Secret>, Error> {
        match self.entry(name)?.get_password() {
            Ok(text) => Ok(Some(Secret::new(text))),
            Err(Refusal::NoEntry) => Ok(None),
            Err(refusal) => Err(failure(refusal)),
        }
    }

    /// Keeps `secret` as `name`, the change held.
    fn set(&self, name: &str, secret: &Secret) -> Result<(), Error> {
        let entry = self.entry(name)?;
        match entry.set_password(secret.expose()) {
            Ok(()) => {}
            // More than one is kept (another program wrote one too): none can be told apart
            // from the others, so they all give way to this one.
            Err(Refusal::Ambiguous(_)) => {
                self.remove(name)?;
                entry.set_password(secret.expose()).map_err(failure)?;
            }
            Err(refusal) => return Err(failure(refusal)),
        }
        match entry.get_password().map(Zeroizing::new) {
            Ok(text) if text.as_str() == secret.expose() => Ok(()),
            Ok(_) | Err(Refusal::NoEntry) => Err(Error::Failed("the password didn’t stay saved".to_owned())),
            Err(refusal) => Err(failure(refusal)),
        }
    }

    /// Forgets the secret kept as `name`, the change held.
    fn remove(&self, name: &str) -> Result<(), Error> {
        let forget = |entry: &Entry| match entry.delete_credential() {
            Ok(()) | Err(Refusal::NoEntry) => Ok(()),
            Err(refusal) => Err(refusal),
        };
        match forget(&self.entry(name)?) {
            Err(Refusal::Ambiguous(entries)) => entries.iter().try_for_each(forget).map_err(failure),
            done => done.map_err(failure),
        }
    }

    fn changing(&self) -> MutexGuard<'_, ()> {
        self.changing.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn entry(&self, name: &str) -> Result<Entry, Error> {
        let store = self.store()?;
        Entry::new_in_store(&store, &self.service, name).map_err(failure)
    }

    fn store(&self) -> Result<Arc<CredentialStore>, Error> {
        let mut store = self.store.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(store) = &*store {
            return Ok(Arc::clone(store));
        }
        let opened = (self.open)().map_err(|refusal| Error::Unavailable(detail(refusal)))?;
        *store = Some(Arc::clone(&opened));
        Ok(opened)
    }
}

impl Keychain for SystemKeychain {
    fn read(&self, account: AccountId) -> Result<Option<Secret>, Error> {
        self.get(&named(account))
    }

    fn write(&self, account: AccountId, secret: &Secret) -> Result<(), Error> {
        let _changing = self.changing();
        self.set(&named(account), secret)
    }

    fn delete(&self, account: AccountId) -> Result<(), Error> {
        let _changing = self.changing();
        self.remove(&named(account))
    }

    fn replace(&self, account: AccountId, old: &Secret, new: &Secret) -> Result<bool, Error> {
        let _changing = self.changing();
        let name = named(account);
        if self.get(&name)?.as_ref() != Some(old) {
            return Ok(false);
        }
        self.set(&name, new)?;
        Ok(true)
    }
}

impl Vault for SystemKeychain {
    fn secret(&self, name: &str) -> Result<Option<Secret>, Error> {
        self.get(name)
    }

    fn keep(&self, name: &str, secret: &Secret) -> Result<(), Error> {
        let _changing = self.changing();
        self.set(name, secret)
    }

    fn forget(&self, name: &str) -> Result<(), Error> {
        let _changing = self.changing();
        self.remove(name)
    }
}

/// The name `account`'s secret is kept as: its id.
pub(crate) fn named(account: AccountId) -> String {
    account.0.to_string()
}

/// What keeps the secrets on this desktop.
#[cfg(target_os = "macos")]
fn platform() -> keyring_core::Result<Arc<CredentialStore>> {
    Ok(apple_native_keyring_store::keychain::Store::new()?)
}

#[cfg(windows)]
fn platform() -> keyring_core::Result<Arc<CredentialStore>> {
    Ok(windows_native_keyring_store::Store::new()?)
}

#[cfg(all(unix, not(target_os = "macos")))]
fn platform() -> keyring_core::Result<Arc<CredentialStore>> {
    Ok(zbus_secret_service_keyring_store::Store::new()?)
}

#[cfg(not(any(unix, windows)))]
fn platform() -> keyring_core::Result<Arc<CredentialStore>> {
    Err(Refusal::NotSupportedByStore("this system has no credential store Ore knows".to_owned()))
}

/// The store's refusal as Ore tells it. What was kept is never part of it: a password that
/// isn't text, or one kept twice, is said so in words of Ore's own.
fn failure(refusal: Refusal) -> Error {
    match refusal {
        Refusal::NoStorageAccess(error) => Error::Locked(error.to_string()),
        Refusal::NoDefaultStore => Error::Unavailable("there is no credential store".to_owned()),
        Refusal::BadEncoding(_) | Refusal::BadDataFormat(..) => {
            Error::Failed("what’s kept there isn’t a password Ore saved".to_owned())
        }
        Refusal::Ambiguous(_) => Error::Failed("more than one password is kept there".to_owned()),
        other => Error::Failed(detail(other)),
    }
}

/// What the system said, without the wrapping keyring-core adds.
fn detail(refusal: Refusal) -> String {
    match refusal {
        Refusal::PlatformFailure(error) | Refusal::NoStorageAccess(error) => error.to_string(),
        other => other.to_string(),
    }
}
