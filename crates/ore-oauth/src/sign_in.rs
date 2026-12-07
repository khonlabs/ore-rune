//! One sign-in on a service's page, from opening the way back to Ore to the account's refresh
//! token: [`SignIn::begin`] gives the page to send the person to, [`SignIn::finish`] waits for them
//! to come back from it. Who signed in is the service's to say: its ID token says it, or its own
//! API when asked with the access token handed out ([`Granted::signed_in`]).

use ore_core::Secret;
use ore_net::Http;

use crate::{Authorization, Client, Identity, Loopback, SignInError, Stopper, exchange};

/// A sign-in under way: the page, and the way back to Ore waiting for the person.
pub struct SignIn {
    client: Client,
    authorization: Authorization,
    loopback: Loopback,
}

/// What the service granted the person who signed in: what keeps the account signed in, an access
/// token to ask its API with now, and who its ID token says signed in and in which directory, where
/// it says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Granted {
    pub refresh: Secret,
    pub access: Secret,
    pub identity: Identity,
    pub tenant: Option<String>,
}

impl Granted {
    /// The sign-in of whoever `identity` says signed in: the ID token's word, or the service API's.
    /// Fails when it names no address.
    pub fn signed_in(self, identity: Identity) -> Result<SignedIn, SignInError> {
        let Some(email) = identity.email else {
            return Err(SignInError::Refused("The service didn’t say which account signed in.".to_owned()));
        };
        Ok(SignedIn { email, name: identity.name, tenant: self.tenant, refresh: self.refresh })
    }
}

/// What a sign-in came to: who signed in, the directory the account is kept in where the ID token
/// names one, and what keeps the account signed in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignedIn {
    pub email: String,
    pub name: Option<String>,
    pub tenant: Option<String>,
    pub refresh: Secret,
}

impl SignIn {
    /// Opens the way back to Ore for a sign-in on `client`'s page, the person's address `hint`ed
    /// where Ore knows it.
    pub fn begin(client: Client, hint: Option<&str>) -> Result<Self, SignInError> {
        let loopback = Loopback::open()?;
        let authorization = Authorization::new(&client, &loopback.redirect(), hint);
        Ok(Self { client, authorization, loopback })
    }

    /// The page to open in the person's browser.
    pub fn page(&self) -> &str {
        self.authorization.url()
    }

    /// What stops [`SignIn::finish`] waiting, from another thread.
    pub fn stopper(&self) -> Stopper {
        self.loopback.stopper()
    }

    /// Waits for the person to come back from the page, and trades the code it sent back for what
    /// the service grants: the account's refresh token, above all.
    pub fn finish(self, http: &dyn Http) -> Result<Granted, SignInError> {
        let answer = self.loopback.wait()?;
        let code = self.authorization.code(&answer)?;
        let tokens = exchange(http, &self.client, &self.authorization, &code)?;
        let refresh = tokens.refresh.ok_or(SignInError::NoRefreshToken)?;
        Ok(Granted { refresh, access: tokens.access, identity: tokens.identity, tenant: tokens.tenant })
    }
}

#[cfg(test)]
mod tests;
