//! The system's credential store, through keyring-core and the store native to each desktop.
//! Each secret is a generic password under the keychain's service, named by its account's id, or
//! by the name a [`Vault`] keeps it as. Credential Manager takes none over 2560 bytes, 1280
//! characters, and a service's refresh token may be longer (Microsoft's has no limit it says): one
//! too long for the store is kept in [`Pieces`].

use std::fmt;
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
    /// Held while a secret is read, kept or forgotten: a replacement never brings back one
    /// forgotten meanwhile, nor takes the place of one given meanwhile, and one in pieces is read
    /// whole.
    using: Mutex<()>,
}

impl SystemKeychain {
    /// The secrets kept under `service`, Ore's own name in the store. Nothing is reached until
    /// the first secret is asked for.
    pub fn new(service: impl Into<String>) -> Self {
        Self::with(service, Box::new(platform))
    }

    pub(crate) fn with(service: impl Into<String>, open: Open) -> Self {
        Self { service: service.into(), open, store: Mutex::new(None), using: Mutex::new(()) }
    }

    /// The secret kept as `name`.
    fn get(&self, name: &str) -> Result<Option<Secret>, Error> {
        let Some(kept) = self.text(name)? else { return Ok(None) };
        let Some(pieces) = Pieces::of(&kept) else { return Ok(Some(Secret::new(kept.as_str()))) };
        let mut whole = Zeroizing::new(String::with_capacity(pieces.count * PIECE * char::MAX_LEN_UTF8));
        for piece in 0..pieces.count {
            let missing = || Error::Failed("part of what’s kept there is missing".to_owned());
            whole.push_str(&self.text(&pieces.side.named(name, piece))?.ok_or_else(missing)?);
        }
        Ok(Some(Secret::new(whole.as_str())))
    }

    /// Keeps `secret` as `name`: in pieces where the store takes none so long.
    fn set(&self, name: &str, secret: &Secret) -> Result<(), Error> {
        let kept_on = if self.put(name, secret.expose())? { None } else { Some(self.set_in_pieces(name, secret)?) };
        for side in Side::BOTH.into_iter().filter(|side| Some(*side) != kept_on) {
            // Of the secret before. Pieces that stay are read no more, and go with the secret.
            self.clear(name, side).ok();
        }
        Ok(())
    }

    /// Keeps `secret` as `name` in pieces: which side they are kept on, the one the secret before
    /// isn't. That one reads whole until the entry at `name` says otherwise, last of all.
    fn set_in_pieces(&self, name: &str, secret: &Secret) -> Result<Side, Error> {
        let before = self.text(name).ok().flatten().and_then(|kept| Pieces::of(&kept));
        let side = before.map_or(Side::A, |before| before.side.other());
        let mut rest = secret.expose();
        let mut count = 0;
        while !rest.is_empty() {
            let end = rest.char_indices().nth(PIECE).map_or(rest.len(), |(at, _)| at);
            let (piece, after) = rest.split_at(end);
            if !self.put(&side.named(name, count), piece)? {
                return Err(Error::Failed("the password is too long to keep".to_owned()));
            }
            rest = after;
            count += 1;
        }
        self.put(name, &Pieces { side, count }.to_string())?;
        Ok(side)
    }

    /// Forgets the secret kept as `name`, and all pieces of it.
    fn remove(&self, name: &str) -> Result<(), Error> {
        self.take(name)?;
        Side::BOTH.into_iter().try_for_each(|side| self.clear(name, side))
    }

    /// Forgets the pieces on `side` of the secret kept as `name`, from the last to the first: where the
    /// store fails partway, those that stay are still found, counting from the first.
    fn clear(&self, name: &str, side: Side) -> Result<(), Error> {
        let mut count = 0;
        while self.text(&side.named(name, count))?.is_some() {
            count += 1;
        }
        (0..count).rev().try_for_each(|piece| self.take(&side.named(name, piece)).map(drop))
    }

    /// What the entry at `name` holds.
    fn text(&self, name: &str) -> Result<Option<Zeroizing<String>>, Error> {
        match self.entry(name)?.get_password() {
            Ok(text) => Ok(Some(Zeroizing::new(text))),
            Err(Refusal::NoEntry) => Ok(None),
            Err(refusal) => Err(failure(refusal)),
        }
    }

    /// Has the entry at `name` hold `text`; false when the store takes none so long.
    fn put(&self, name: &str, text: &str) -> Result<bool, Error> {
        let entry = self.entry(name)?;
        let kept = match entry.set_password(text) {
            // More than one is kept (another program wrote one too): none can be told apart
            // from the others, so they all give way to this one.
            Err(Refusal::Ambiguous(_)) => {
                self.take(name)?;
                entry.set_password(text)
            }
            kept => kept,
        };
        match kept {
            Ok(()) => {}
            Err(Refusal::TooLong(..)) => return Ok(false),
            Err(refusal) => return Err(failure(refusal)),
        }
        match entry.get_password().map(Zeroizing::new) {
            Ok(there) if there.as_str() == text => Ok(true),
            Ok(_) | Err(Refusal::NoEntry) => Err(Error::Failed("the password didn’t stay saved".to_owned())),
            Err(refusal) => Err(failure(refusal)),
        }
    }

    /// Takes the entry at `name` away; false when there was none.
    fn take(&self, name: &str) -> Result<bool, Error> {
        let forget = |entry: &Entry| match entry.delete_credential() {
            Ok(()) => Ok(true),
            Err(Refusal::NoEntry) => Ok(false),
            Err(refusal) => Err(refusal),
        };
        match forget(&self.entry(name)?) {
            Err(Refusal::Ambiguous(entries)) => {
                entries.iter().try_for_each(|entry| forget(entry).map(|_| ())).map_err(failure)?;
                Ok(true)
            }
            done => done.map_err(failure),
        }
    }

    fn using(&self) -> MutexGuard<'_, ()> {
        self.using.lock().unwrap_or_else(PoisonError::into_inner)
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
        let _using = self.using();
        self.get(&named(account))
    }

    fn write(&self, account: AccountId, secret: &Secret) -> Result<(), Error> {
        let _using = self.using();
        self.set(&named(account), secret)
    }

    fn delete(&self, account: AccountId) -> Result<(), Error> {
        let _using = self.using();
        self.remove(&named(account))
    }

    fn replace(&self, account: AccountId, old: &Secret, new: &Secret) -> Result<bool, Error> {
        let _using = self.using();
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
        let _using = self.using();
        self.get(name)
    }

    fn keep(&self, name: &str, secret: &Secret) -> Result<(), Error> {
        let _using = self.using();
        self.set(name, secret)
    }

    fn forget(&self, name: &str) -> Result<(), Error> {
        let _using = self.using();
        self.remove(name)
    }
}

/// The most characters in a piece: whichever they are, Credential Manager takes as many.
const PIECE: usize = 600;

/// How a secret too long for the store is kept: in pieces, each in an entry of its own, and this in
/// the secret's own entry.
struct Pieces {
    side: Side,
    count: usize,
}

/// Which of its two sets of names a secret's pieces are kept under. Each secret in pieces goes on
/// the side the one before it isn't.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    A,
    B,
}

impl Pieces {
    /// What tells it from a secret, which has no such character in it.
    const MARK: &str = "\u{1}ore-pieces:";

    /// The pieces `kept` stands for; none when it is a secret itself.
    fn of(kept: &str) -> Option<Self> {
        let said = kept.strip_prefix(Self::MARK)?;
        let side = Side::BOTH.into_iter().find(|side| said.starts_with(side.letter()))?;
        Some(Self { side, count: said[1..].parse().ok()? })
    }
}

impl fmt::Display for Pieces {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}{}", Self::MARK, self.side.letter(), self.count)
    }
}

impl Side {
    const BOTH: [Self; 2] = [Self::A, Self::B];

    fn letter(self) -> char {
        match self {
            Self::A => 'a',
            Self::B => 'b',
        }
    }

    fn other(self) -> Self {
        match self {
            Self::A => Self::B,
            Self::B => Self::A,
        }
    }

    /// The name of piece `piece` on this side of the secret kept as `name`.
    fn named(self, name: &str, piece: usize) -> String {
        format!("{name}.{}{piece}", self.letter())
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
