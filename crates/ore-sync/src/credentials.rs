//! What an account signs in to its servers with: a password, or the refresh token a web service
//! handed out when the person signed in on its page ([`RefreshToken`]; Google's is kept with the
//! client it was handed to, [`GoogleGrant`](crate::google::GoogleGrant)). An account Ore has keeps
//! either in the system's credential store, read each time a connection signs in: one changed
//! there is the one the next connection uses, and no password is kept in memory between
//! connections. A password the person has just given is held as given, to sign in with before it
//! is kept.

use std::sync::Arc;

use ore_core::{AccountId, Secret, ServerError};
use ore_keychain::Keychain;
use ore_oauth::{Client, Grant, Keep};

/// Where an account's password comes from.
#[derive(Clone)]
pub struct Credentials(Source);

#[derive(Clone)]
enum Source {
    /// Kept in `keychain` under `account`.
    Kept { keychain: Arc<dyn Keychain>, account: AccountId },
    /// Just given by the person, and kept nowhere yet.
    Given(Secret),
}

impl Credentials {
    /// The password kept in `keychain` for `account`.
    pub fn new(keychain: Arc<dyn Keychain>, account: AccountId) -> Self {
        Self(Source::Kept { keychain, account })
    }

    /// `password`, as the person gave it, for signing in before it is kept.
    pub fn given(password: Secret) -> Self {
        Self(Source::Given(password))
    }

    /// The account's password now, as [`kept`] reads it when it is kept.
    pub(crate) fn password(&self) -> Result<Secret, ServerError> {
        match &self.0 {
            Source::Kept { keychain, account } => kept(&**keychain, *account),
            Source::Given(password) => Ok(password.clone()),
        }
    }
}

/// The refresh token kept in the system's credential store for an account that signed in on the page of
/// a service where Ore is one client for everyone: what its access tokens are traded for, by that.
pub struct RefreshToken {
    client: Client,
    keychain: Arc<dyn Keychain>,
    account: AccountId,
}

impl RefreshToken {
    /// The refresh token `client` was handed, kept in `keychain` for `account`.
    pub fn new(client: Client, keychain: Arc<dyn Keychain>, account: AccountId) -> Self {
        Self { client, keychain, account }
    }
}

impl Keep for RefreshToken {
    fn read(&self) -> Result<Grant, ServerError> {
        Ok(Grant { client: self.client.clone(), refresh: kept(&*self.keychain, self.account)? })
    }

    fn replace(&self, old: &Grant, new: &Secret) -> Result<bool, ServerError> {
        let replaced = self.keychain.replace(self.account, &old.refresh, new);
        replaced.map_err(|error| ServerError::Unavailable(error.to_string()))
    }
}

/// The secret `keychain` keeps for `account` now. None kept is [`ServerError::NoCredentials`]; a
/// store Ore can't reach or isn't let into stops everything until it can be read again.
pub(crate) fn kept(keychain: &dyn Keychain, account: AccountId) -> Result<Secret, ServerError> {
    match keychain.read(account) {
        Ok(Some(secret)) => Ok(secret),
        Ok(None) => Err(ServerError::NoCredentials),
        Err(error) => Err(ServerError::Unavailable(error.to_string())),
    }
}

#[cfg(test)]
mod tests;
