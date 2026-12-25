//! Trading with a service's token server (RFC 6749 §4.1.3, §6; RFC 7009): a sign-in's code for the
//! account's first tokens, its refresh token for access tokens as each runs out, and, when the
//! person is done with the account, the grant ended.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use jiff::SignedDuration;
use ore_core::{Secret, ServerError};
use ore_net::{FetchError, Http, Request, Response};
use serde::Deserialize;

use crate::refusal::Refusal;
use crate::{Authorization, Client, form};

/// How long an access token lasts when the server doesn't say.
const DEFAULT_LIFETIME: SignedDuration = SignedDuration::from_hours(1);

/// What the token server handed out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tokens {
    /// What requests carry, for as long as it `lasts` from when it was handed out.
    pub access: Secret,
    pub lasts: SignedDuration,
    /// What trades for the next access token: handed out with the first, and again where the
    /// server replaces it.
    pub refresh: Option<Secret>,
    /// What the person let Ore do, where the server says: all that was asked where it doesn't
    /// (RFC 6749 §5.1).
    pub scopes: Option<Vec<String>>,
    /// Who signed in, where the server says (OpenID Connect).
    pub identity: Identity,
    /// The directory the account is kept in, where the service keeps several and its ID token
    /// names it: a Microsoft tenant.
    pub tenant: Option<String>,
}

impl Tokens {
    /// Whether they let Ore do what `scope` names.
    pub fn allow(&self, scope: &str) -> bool {
        self.scopes.as_ref().is_none_or(|scopes| scopes.iter().any(|allowed| allowed == scope))
    }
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
) -> Result<Tokens, ServerError> {
    let pairs = [
        ("grant_type", "authorization_code"),
        ("code", code),
        ("code_verifier", authorization.pkce().verifier().expose()),
        ("redirect_uri", authorization.redirect()),
    ];
    ask(http, client, &pairs)
}

/// A new access token, traded for the account's `refresh` token.
pub fn refresh(http: &dyn Http, client: &Client, refresh: &Secret) -> Result<Tokens, ServerError> {
    ask(http, client, &[("grant_type", "refresh_token"), ("refresh_token", refresh.expose())])
}

/// Ends the grant behind `token`, where the service can. Google ends every token of the grant
/// with it, the account's other copies of Ore included. One already ended is ended.
pub fn revoke(http: &dyn Http, client: &Client, token: &Secret) -> Result<(), ServerError> {
    let Some(endpoint) = &client.revoke else { return Ok(()) };
    // In the body, never the address, so the token stays out of every log along the way.
    let body = form::encode(&[("token", token.expose())]);
    let request = Request::post(endpoint).body("application/x-www-form-urlencoded", body);
    let response = http.send(&request).map_err(|error| unreachable(client.service, &error))?;
    match response.status {
        // 400: already ended, or never was.
        200..=299 | 400 => Ok(()),
        status => Err(refusal(client.service, status, None)),
    }
}

/// Asks `client`'s token server with `pairs`, Ore's registration added.
fn ask(http: &dyn Http, client: &Client, pairs: &[(&str, &str)]) -> Result<Tokens, ServerError> {
    let mut pairs = pairs.to_vec();
    pairs.push(("client_id", &client.id));
    if let Some(secret) = &client.secret {
        pairs.push(("client_secret", secret));
    }
    let request = Request::post(&client.token)
        .header("Accept", "application/json")
        .body("application/x-www-form-urlencoded", form::encode(&pairs));
    let answer = http.send(&request).map_err(|error| unreachable(client.service, &error))?;
    read(client.service, &answer)
}

#[derive(Deserialize)]
struct Answer {
    access_token: Option<String>,
    expires_in: Option<i64>,
    refresh_token: Option<String>,
    scope: Option<String>,
    id_token: Option<String>,
    error: Option<String>,
    /// Microsoft's: what the refusal comes to, where `error` says too little.
    suberror: Option<String>,
}

impl Answer {
    /// Why the server turned down what it was asked, where it says.
    fn refusal(&self) -> Option<Refusal> {
        self.error.as_deref().map(|error| Refusal::of(error, self.suberror.as_deref()))
    }
}

/// The tokens in the `response` of `service`'s token server, or what its refusal means. An answer
/// with no token in it is none of the server's, or none Ore can use: no token for now.
fn read(service: &str, response: &Response) -> Result<Tokens, ServerError> {
    let answer = serde_json::from_slice::<Answer>(&response.body).ok();
    let answer = match answer {
        Some(answer) if response.is_success() => answer,
        refused => return Err(refusal(service, response.status, refused.as_ref())),
    };
    let Some(access) = answer.access_token else {
        return Err(ServerError::Unavailable(format!("{service}’s sign-in server handed out no access token.")));
    };
    let claims = answer.id_token.as_deref().map(Claims::of).unwrap_or_default();
    Ok(Tokens {
        access: Secret::new(access),
        lasts: answer.expires_in.map_or(DEFAULT_LIFETIME, |seconds| SignedDuration::from_secs(seconds.max(0))),
        refresh: answer.refresh_token.map(Secret::new),
        scopes: answer.scope.map(|scope| scope.split_whitespace().map(str::to_owned).collect()),
        identity: claims.identity(),
        tenant: claims.tid,
    })
}

/// What `service`'s token server answering `status` with no token, saying `answer`, means for the
/// account. Only what the server says why in OAuth's words is about the account
/// ([`Refusal::stops`]): anything else is the server out of order for now, or not the server at all
/// (a proxy, a network that wants signing in to).
fn refusal(service: &str, status: u16, answer: Option<&Answer>) -> ServerError {
    match (status, answer.and_then(Answer::refusal)) {
        (429, _) => ServerError::RateLimited(format!("{service} asked Ore to slow down for a while.")),
        // Failed on its own, with a code none of OAuth's.
        (500.., Some(Refusal::Misasked)) => Refusal::Busy.stops(service),
        (_, Some(refusal)) => refusal.stops(service),
        // An answer of the server's that lets nobody in, without a word why.
        (401, None) if answer.is_some() => Refusal::Ended.stops(service),
        (_, None) => ServerError::Unavailable(format!("{service}’s sign-in server answered {status}.")),
    }
}

/// What an OpenID Connect ID token says about who signed in.
#[derive(Default, Deserialize)]
struct Claims {
    email: Option<String>,
    preferred_username: Option<String>,
    name: Option<String>,
    /// Microsoft's: the tenant the account is kept in.
    tid: Option<String>,
}

impl Claims {
    /// What `token` claims; nothing, where it doesn't read. Its signature isn't checked: it comes
    /// straight from the token server, over TLS (OpenID Connect Core §3.1.3.7).
    fn of(token: &str) -> Self {
        token
            .split('.')
            .nth(1)
            .and_then(|payload| URL_SAFE_NO_PAD.decode(payload.trim_end_matches('=')).ok())
            .and_then(|json| serde_json::from_slice(&json).ok())
            .unwrap_or_default()
    }

    /// Who the claims say signed in: an address only where one is.
    fn identity(&self) -> Identity {
        let email = self.email.as_ref().or(self.preferred_username.as_ref());
        Identity {
            email: email.filter(|email| email.contains('@')).cloned(),
            name: self.name.clone().filter(|name| !name.trim().is_empty()),
        }
    }
}

/// No answer from `service`'s token server is no answer from the service.
fn unreachable(service: &str, error: &FetchError) -> ServerError {
    ServerError::Unavailable(error.told(service))
}

#[cfg(test)]
mod tests;
