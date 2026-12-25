//! The sign-in page the person is sent to, and what it sends back (RFC 6749 §4.1, RFC 7636).

use std::fmt;

use ore_core::ServerError;

use crate::pkce::random_text;
use crate::refusal::Refusal;
use crate::{Client, Pkce, form};

/// What a sign-in is for, which decides whom its page offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose<'a> {
    /// Adding an account: the page has the person choose which. Left to itself, it signs in whoever
    /// their browser is signed in as without a word, and one more account could never be added.
    Add,
    /// Signing the account at this address in again: the page offers it first, and is done at once
    /// where their browser is signed in to it.
    Renew(&'a str),
}

impl<'a> Purpose<'a> {
    /// What the page is asked for it, named alike by Microsoft
    /// (<https://learn.microsoft.com/en-us/entra/identity-platform/v2-oauth2-auth-code-flow>) and
    /// Google (<https://developers.google.com/identity/openid-connect/openid-connect>). Google hands
    /// a desktop app a refresh token whatever it is asked
    /// (<https://developers.google.com/identity/protocols/oauth2/native-app>), so consent need not
    /// be asked for again to have one.
    fn asked(self) -> (&'static str, &'a str) {
        match self {
            Self::Add => ("prompt", "select_account"),
            Self::Renew(address) => ("login_hint", address),
        }
    }
}

/// One sign-in: the page to send the person to, and what tells its answer from any other.
#[derive(Clone, Debug)]
pub struct Authorization {
    /// The service whose page it is, as people know it.
    service: &'static str,
    /// What the page sends back as it was given, so that an answer to another sign-in, or one made
    /// up, is told apart.
    state: String,
    pkce: Pkce,
    redirect: String,
    url: String,
}

impl Authorization {
    /// The sign-in page of `client`'s service, which sends the browser back to `redirect`, for a
    /// sign-in for `purpose`.
    pub fn new(client: &Client, redirect: &str, purpose: Purpose) -> Self {
        Self::with(client, redirect, purpose, random_text(), Pkce::new())
    }

    pub(crate) fn with(client: &Client, redirect: &str, purpose: Purpose, state: String, pkce: Pkce) -> Self {
        let scope = client.scopes.join(" ");
        let pairs = [
            ("client_id", client.id.as_str()),
            ("redirect_uri", redirect),
            ("response_type", "code"),
            ("scope", scope.as_str()),
            ("code_challenge", pkce.challenge()),
            ("code_challenge_method", "S256"),
            ("state", state.as_str()),
            purpose.asked(),
        ];
        let url = format!("{}?{}", client.authorize, form::encode(&pairs));
        Self { service: client.service, state, pkce, redirect: redirect.to_owned(), url }
    }

    /// The page to open in the person's browser.
    pub fn url(&self) -> &str {
        &self.url
    }

    pub(crate) fn pkce(&self) -> &Pkce {
        &self.pkce
    }

    pub(crate) fn redirect(&self) -> &str {
        &self.redirect
    }

    /// What `query`, that of an address the browser was sent to, answers this sign-in: the code, as
    /// the person signed in and let Ore in, or why there is none. None when it answers another
    /// sign-in, or is made up: only the page knows the `state` (RFC 6749 §10.12), which it sends
    /// back with a refusal too (§4.1.2.1). Microsoft's examples of one leave it out
    /// (<https://learn.microsoft.com/en-us/entra/identity-platform/v2-oauth2-auth-code-flow>), and
    /// one made up lets nobody in.
    pub(crate) fn answer(&self, query: &[(String, String)]) -> Option<Result<String, SignInError>> {
        let value = |name: &str| query.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str());
        let error = value("error");
        match value("state") {
            Some(state) if state == self.state => {}
            None if error.is_some() => {}
            _ => return None,
        }
        Some(match (error, value("code")) {
            (Some("access_denied"), _) => Err(SignInError::Declined),
            (Some(error), _) => Err(SignInError::Refused(Refusal::of(error, None).told(self.service))),
            (None, Some(code)) if !code.is_empty() => Ok(code.to_owned()),
            (None, _) => Err(SignInError::Refused("The sign-in page sent no code back.".to_owned())),
        })
    }
}

/// Why signing in on a service's page didn't let Ore in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignInError {
    /// The person didn't let Ore in.
    Declined,
    /// The service wouldn't, or didn't say what Ore needs to know: what to tell the person of it.
    Refused(String),
    /// The sign-in was stopped before the browser came back.
    Stopped,
    /// The person let Ore in, but not at their mail: the service's page has them choose what they
    /// allow. Names the service.
    NoMail(&'static str),
    /// The service let Ore in, but without a refresh token: the account couldn't stay signed in.
    NoRefreshToken,
    /// Ore couldn't listen on this computer for the browser to come back. Says why, for a log.
    NoLoopback(String),
    /// Trading the code, or reading who signed in, failed.
    Server(ServerError),
}

impl fmt::Display for SignInError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Declined => f.write_str("Ore wasn’t given access."),
            Self::Refused(why) => f.write_str(why),
            Self::Stopped => f.write_str("The sign-in was cancelled."),
            Self::NoMail(service) => write!(
                f,
                "{service} says you didn’t allow Ore your mail. Sign in again, and select everything {service}’s page \
                 lists for Ore."
            ),
            Self::NoRefreshToken => f.write_str(
                "Ore wasn’t allowed to stay signed in. Remove Ore from your account’s third-party access, then try again.",
            ),
            Self::NoLoopback(why) => write!(f, "Ore couldn’t wait for your browser to come back: {why}."),
            Self::Server(error) => error.fmt(f),
        }
    }
}

impl From<ServerError> for SignInError {
    fn from(error: ServerError) -> Self {
        Self::Server(error)
    }
}

#[cfg(test)]
mod tests;
