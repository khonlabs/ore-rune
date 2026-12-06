//! Each account's secret, the password it signs in with, kept in the system's credential store
//! (the login keychain on macOS, Credential Manager on Windows, the Secret Service on Linux) and
//! never in Ore's own files. A call can take as long as the system does, asking the person to
//! unlock it included: make them on worker threads, never the UI thread.

#![forbid(unsafe_code)]

mod memory;
mod system;

#[cfg(test)]
mod tests;

use std::fmt;

use ore_core::AccountId;
use zeroize::Zeroizing;

pub use memory::MemoryKeychain;
pub use system::SystemKeychain;

/// What an account signs in with. Its text is wiped from memory once it is dropped, and never
/// shows in a debug print.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(Zeroizing<String>);

impl Secret {
    pub fn new(text: impl Into<String>) -> Self {
        Self(Zeroizing::new(text.into()))
    }

    /// The text itself, for the server that asks for it.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(…)")
    }
}

/// Where the accounts' secrets are kept.
pub trait Keychain: Send + Sync {
    /// The secret kept for `account`; `None` when there is none.
    fn read(&self, account: AccountId) -> Result<Option<Secret>, Error>;

    /// Keeps `secret` for `account`, in place of any it had. Kept means it reads back: a store
    /// that takes it and loses it fails now, not at the account's next sign-in.
    fn write(&self, account: AccountId, secret: &Secret) -> Result<(), Error>;

    /// Forgets `account`'s secret. One that isn't there is forgotten already.
    fn delete(&self, account: AccountId) -> Result<(), Error>;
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
