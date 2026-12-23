//! Each account's secret, the password it signs in with, and the assistant's API keys, kept in the
//! system's credential store (the login keychain on macOS, Credential Manager on Windows, the
//! Secret Service on Linux) and never in Ore's own files. A call can take as long as the system
//! does, asking the person to unlock it included: make them on worker threads, never the UI
//! thread.

#![forbid(unsafe_code)]

mod memory;
mod system;

#[cfg(test)]
mod tests;

use std::fmt;

use ore_core::{AccountId, Secret};

pub use memory::MemoryKeychain;
pub use system::SystemKeychain;

/// Where the accounts' secrets are kept.
pub trait Keychain: Send + Sync {
    /// The secret kept for `account`; `None` when there is none.
    fn read(&self, account: AccountId) -> Result<Option<Secret>, Error>;

    /// Keeps `secret` for `account`, in place of any it had. Kept means it reads back: a store
    /// that takes it and loses it fails now, not at the account's next sign-in.
    fn write(&self, account: AccountId, secret: &Secret) -> Result<(), Error>;

    /// Forgets `account`'s secret. One that isn't there is forgotten already.
    fn delete(&self, account: AccountId) -> Result<(), Error>;

    /// Keeps `new` for `account` in place of `old`, as one step among the changes made through this
    /// keychain: where another is kept by then (the person gave it meanwhile), or none (forgotten,
    /// its account removed), it stays so, and false says so.
    fn replace(&self, account: AccountId, old: &Secret, new: &Secret) -> Result<bool, Error>;
}

/// Secrets kept by name, apart from any account: the API key for each provider the assistant
/// asks. A keychain kept under its own service, so no name meets an account's.
pub trait Vault: Send + Sync {
    /// The secret kept as `name`; `None` when there is none.
    fn secret(&self, name: &str) -> Result<Option<Secret>, Error>;

    /// Keeps `secret` as `name`, in place of any it had, read back as [`Keychain::write`] is.
    fn keep(&self, name: &str, secret: &Secret) -> Result<(), Error>;

    /// Forgets the secret kept as `name`. One that isn't there is forgotten already.
    fn forget(&self, name: &str) -> Result<(), Error>;
}

/// Why a secret couldn't be read, kept or forgotten. What the system said comes along, as a
/// sentence for the person; never the secret.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// There is no credential store to reach: on Linux, no Secret Service is running.
    Unavailable(String),
    /// The store is locked, or kept Ore out.
    Locked(String),
    /// The store failed at what it was asked.
    Failed(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable(detail) => write!(f, "Ore can’t reach {STORE}: {detail}"),
            Self::Locked(detail) => write!(f, "Ore wasn’t let into {STORE}: {detail}"),
            Self::Failed(detail) => write!(f, "Ore couldn’t use {STORE}: {detail}"),
        }
    }
}

impl std::error::Error for Error {}

/// What the person knows this computer's credential store as, in the middle of a sentence.
#[cfg(target_os = "macos")]
pub const STORE: &str = "the keychain";
#[cfg(windows)]
pub const STORE: &str = "Credential Manager";
#[cfg(not(any(target_os = "macos", windows)))]
pub const STORE: &str = "the system keyring";
