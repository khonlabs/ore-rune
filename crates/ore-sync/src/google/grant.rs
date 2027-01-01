//! What Ore keeps of a sign-in to Google in the system's credential store: the refresh token, with the
//! client it was handed to, as each account's may be another ([`GoogleGrant`]). One sign-in kept before
//! Ore kept the client with it can't be traded any more, by anyone: it is as good as none
//! ([`ServerError::NoCredentials`]), and the person signs in again.

use std::borrow::Cow;
use std::sync::Arc;

use ore_core::adding::GoogleClient;
use ore_core::{AccountId, Secret, ServerError};
use ore_keychain::Keychain;
use ore_net::Http;
use ore_oauth::{Grant, Keep};
use serde::{Deserialize, Serialize};

use super::client::client;
use crate::credentials::kept;

/// Where Google ends a grant.
const REVOKE: &str = "https://oauth2.googleapis.com/revoke";

/// A grant as it is kept: JSON, which no refresh token of Google's reads as.
#[derive(Serialize, Deserialize)]
struct Written<'a> {
    #[serde(borrow)]
    client_id: Cow<'a, str>,
    #[serde(borrow)]
    client_secret: Cow<'a, str>,
    #[serde(borrow)]
    refresh_token: Cow<'a, str>,
}

/// What to keep of a sign-in through `registered`, which Google handed `refresh`.
pub fn keep(registered: &GoogleClient, refresh: &Secret) -> Secret {
    let written = Written {
        client_id: registered.id.as_str().into(),
        client_secret: registered.secret.expose().into(),
        refresh_token: refresh.expose().into(),
    };
    #[expect(clippy::expect_used, reason = "three texts always write as JSON")]
    Secret::new(serde_json::to_string(&written).expect("text writes as JSON"))
}

/// The client a sign-in `kept` went through, and the refresh token Google handed it; none for one kept
/// without its client.
fn read(kept: &Secret) -> Option<(GoogleClient, Secret)> {
    let Written { client_id, client_secret, refresh_token } = serde_json::from_str(kept.expose()).ok()?;
    let client = GoogleClient { id: client_id.into_owned(), secret: Secret::new(client_secret), project: None };
    Some((client, Secret::new(refresh_token)))
}

/// The client the sign-in `keychain` keeps for `account` went through; none when nothing is kept for it,
/// or no client with it.
pub fn kept_client(keychain: &dyn Keychain, account: AccountId) -> Result<Option<GoogleClient>, ServerError> {
    match kept(keychain, account) {
        Ok(kept) => Ok(read(&kept).map(|(client, _)| client)),
        Err(ServerError::NoCredentials) => Ok(None),
        Err(error) => Err(error),
    }
}

/// Ends Ore's access to the account whose sign-in was `kept`, whether or not its client was kept with
/// it: Google asks for the token alone.
pub fn revoke(http: &dyn Http, kept: &Secret) -> Result<(), ServerError> {
    let refresh = read(kept).map_or_else(|| kept.clone(), |(_, refresh)| refresh);
    ore_oauth::revoke(http, "Google", REVOKE, &refresh)
}

/// The sign-in to Google kept in the system's credential store for an account: what its access tokens
/// are traded for.
pub struct GoogleGrant {
    keychain: Arc<dyn Keychain>,
    account: AccountId,
}

impl GoogleGrant {
    /// The sign-in kept in `keychain` for `account`.
    pub fn new(keychain: Arc<dyn Keychain>, account: AccountId) -> Self {
        Self { keychain, account }
    }
}

impl Keep for GoogleGrant {
    fn read(&self) -> Result<Grant, ServerError> {
        let (registered, refresh) = read(&kept(&*self.keychain, self.account)?).ok_or(ServerError::NoCredentials)?;
        Ok(Grant { client: client(&registered), refresh })
    }

    fn replace(&self, old: &Grant, new: &Secret) -> Result<bool, ServerError> {
        let kept = match kept(&*self.keychain, self.account) {
            Ok(kept) => kept,
            Err(ServerError::NoCredentials) => return Ok(false),
            Err(error) => return Err(error),
        };
        let Some((registered, refresh)) = read(&kept) else { return Ok(false) };
        if (Grant { client: client(&registered), refresh }) != *old {
            return Ok(false);
        }
        self.keychain
            .replace(self.account, &kept, &keep(&registered, new))
            .map_err(|error| ServerError::Unavailable(error.to_string()))
    }
}

#[cfg(test)]
mod tests;
