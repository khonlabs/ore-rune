//! Trading with a service's token server (RFC 6749 §4.1.3, §6; RFC 7009): a sign-in's code for the
//! account's first tokens, its refresh token for access tokens as each runs out, and, when the
//! person is done with the account, the grant ended.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use jiff::{SignedDuration, Timestamp};
use ore_core::{Secret, ServerError};
use ore_net::{FetchError, Http, Request, Response};
use serde::Deserialize;

use crate::{Authorization, Client, form};

/// How long an access token lasts when the server doesn't say.
const DEFAULT_LIFETIME: SignedDuration = SignedDuration::from_hours(1);

/// What the token server handed out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tokens {
    /// What requests carry, until `expires`.
    pub access: Secret,
    pub expires: Timestamp,
    /// What trades for the next access token: handed out with the first, and again where the
    /// server replaces it.
    pub refresh: Option<Secret>,
    /// Who signed in, where the server says (OpenID Connect).
    pub identity: Identity,
}

/// Who signed in, as the server's ID token says. Read for what it says about the account, and only
/// from the token server itself, over a connection checked as the server's: never trusted to let
/// anyone in.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Identity {
    pub email: Option<String>,
    pub name: Option<String>,
}

/// The account's first tokens, traded for the `code` the sign-in page sent back to
/// `authorization`.
pub fn exchange(
    http: &dyn Http,
    client: &Client,
    authorization: &Authorization,
    code: &str,
    now: Timestamp,
) -> Result<Tokens, ServerError> {
    let pairs = [
        ("grant_type", "authorization_code"),
        ("code", code),
        ("code_verifier", authorization.pkce().verifier().expose()),
        ("redirect_uri", authorization.redirect()),
    ];
    ask(http, client, &pairs, now)
}

/// A new access token, traded for the account's `refresh` token.
pub fn refresh(http: &dyn Http, client: &Client, refresh: &Secret, now: Timestamp) -> Result<Tokens, ServerError> {
    ask(http, client, &[("grant_type", "refresh_token"), ("refresh_token", refresh.expose())], now)
}

/// Ends the grant behind `token`, where the service can. Google ends every token of the grant
/// with it, the account's other copies of Ore included. One already ended is ended.
pub fn revoke(http: &dyn Http, client: &Client, token: &Secret) -> Result<(), ServerError> {
    let Some(endpoint) = &client.revoke else { return Ok(()) };
    // In the body, never the address, so the token stays out of every log along the way.
    let body = form::encode(&[("token", token.expose())]);
    let request = Request::post(endpoint).body("application/x-www-form-urlencoded", body);
    let response = http.send(&request).map_err(unreachable)?;
    match response.status {
        // 400: already ended, or never was.
        200..=299 | 400 => Ok(()),
        status => Err(refusal(status, None)),
    }
}

/// Asks `client`'s token server with `pairs`, Ore's registration added.
fn ask(http: &dyn Http, client: &Client, pairs: &[(&str, &str)], now: Timestamp) -> Result<Tokens, ServerError> {
    let mut pairs = pairs.to_vec();
    pairs.push(("client_id", &client.id));
    if let Some(secret) = &client.secret {
        pairs.push(("client_secret", secret));
    }
    let request = Request::post(&client.token)
        .header("Accept", "application/json")
        .body("application/x-www-form-urlencoded", form::encode(&pairs));
    read(&http.send(&request).map_err(unreachable)?, now)
}

#[derive(Deserialize)]
struct Answer {
    access_token: Option<String>,
    expires_in: Option<i64>,
    refresh_token: Option<String>,
    id_token: Option<String>,
    error: Option<String>,
    error_description: Option<String>,
}

/// The tokens in a token server's `response`, or what its refusal means.
pub(crate) fn read(response: &Response, now: Timestamp) -> Result<Tokens, ServerError> {
    let answer = serde_json::from_slice::<Answer>(&response.body).ok();
    let answer = match answer {
        Some(answer) if response.is_success() => answer,
        refused => return Err(refusal(response.status, refused.as_ref())),
    };
    let Some(access) = answer.access_token else {
        return Err(ServerError::Garbled("The sign-in server handed out no access token.".to_owned()));
    };
    let lifetime = answer.expires_in.map_or(DEFAULT_LIFETIME, |seconds| SignedDuration::from_secs(seconds.max(0)));
    Ok(Tokens {
        access: Secret::new(access),
        expires: now.saturating_add(lifetime).unwrap_or(now),
        refresh: answer.refresh_token.map(Secret::new),
        identity: answer.id_token.as_deref().map(identity).unwrap_or_default(),
    })
}

/// What a token server's refusal means for the account.
fn refusal(status: u16, answer: Option<&Answer>) -> ServerError {
    let error = answer.and_then(|answer| answer.error.as_deref());
    let why = answer
        .and_then(|answer| answer.error_description.as_deref())
        .or(error)
        .map_or_else(|| format!("The sign-in server answered {status}."), str::to_owned);
    match (status, error) {
        // The grant ended (revoked, expired, a password changed), or the service wants the person
        // back on its page (another factor, new consent): only signing in again moves on.
        (_, Some("invalid_grant" | "interaction_required" | "consent_required" | "login_required")) | (401, _) => {
            ServerError::SignInRefused(why)
        }
        (429, _) => ServerError::RateLimited(why),
        (500.., _) | (_, Some("temporarily_unavailable")) => ServerError::Unavailable(why),
        _ => ServerError::Refused(why),
    }
}

/// Who an OpenID Connect ID token says signed in. Its signature isn't checked: it comes straight
/// from the token server, over TLS (OpenID Connect Core §3.1.3.7).
fn identity(token: &str) -> Identity {
    #[derive(Deserialize)]
    struct Claims {
        email: Option<String>,
        preferred_username: Option<String>,
        name: Option<String>,
    }
    let claims = token
        .split('.')
        .nth(1)
        .and_then(|payload| URL_SAFE_NO_PAD.decode(payload.trim_end_matches('=')).ok())
        .and_then(|json| serde_json::from_slice::<Claims>(&json).ok());
    claims.map_or_else(Identity::default, |claims| Identity {
        email: claims.email.or(claims.preferred_username).filter(|email| email.contains('@')),
        name: claims.name.filter(|name| !name.trim().is_empty()),
    })
}

/// No answer from a token server is no answer from the service.
fn unreachable(error: FetchError) -> ServerError {
    ServerError::Unavailable(error.to_string())
}

#[cfg(test)]
mod tests;
