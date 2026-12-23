//! The access tokens an account's requests carry: one held in memory while it lasts, and a new one
//! traded for the account's refresh token when it is about to run out or a service turns it down.

use std::sync::{Arc, Mutex, PoisonError};

use jiff::{SignedDuration, Timestamp};
use ore_core::{Secret, ServerError};
use ore_net::Http;

use crate::{Client, tokens};

/// What tells the time: the app's clock, or a test's.
pub type Clock = Arc<dyn Fn() -> Timestamp + Send + Sync>;

/// Where an account's refresh token is kept: the system's credential store.
pub trait Keep: Send + Sync {
    /// The refresh token kept now. One changed there (the person signed in again) is the one the
    /// next trade uses.
    fn read(&self) -> Result<Secret, ServerError>;

    /// Keeps `new`, which the service handed out in place of `old`, as one step among whatever else
    /// changes what is kept: where another is kept by then (the person signed in again while `old`
    /// was traded), or none (the account was removed), it stays so, and false says so.
    fn replace(&self, old: &Secret, new: &Secret) -> Result<bool, ServerError>;
}

/// How long before it runs out an access token is traded for a new one: time for a request that
/// carries it to arrive.
const MARGIN: SignedDuration = SignedDuration::from_secs(60);

/// Hands an account's requests an access token, trading for a new one as needed. Shared by
/// whatever asks the account's services (its worker, its sending): one trade at a time, which the
/// others wait for and share.
pub struct AccessTokens {
    client: Client,
    http: Arc<dyn Http>,
    keep: Box<dyn Keep>,
    clock: Clock,
    held: Mutex<Held>,
}

#[derive(Default)]
struct Held {
    /// The access token handed out.
    current: Option<Current>,
    /// The refresh token the service last turned down for good, and why: traded again only once
    /// another is kept, so every request fails at once instead of asking the service again.
    refused: Option<(Secret, ServerError)>,
}

/// An access token handed out, with when it runs out and the refresh token it was traded for.
struct Current {
    access: Secret,
    expires: Timestamp,
    from: Secret,
}

impl AccessTokens {
    pub fn new(client: Client, http: Arc<dyn Http>, keep: impl Keep + 'static, clock: Clock) -> Self {
        Self { client, http, keep: Box::new(keep), clock, held: Mutex::default() }
    }

    /// An access token for a request now: the one held while it lasts, or one traded for the
    /// refresh token kept. Whatever keeps one from being had stops everything asked for the account
    /// ([`ServerError::stops_all`]), never the one request alone: that says nothing of what was asked.
    pub fn token(&self) -> Result<Secret, ServerError> {
        self.held_or_traded().map_err(|error| match error {
            ServerError::Refused(why) | ServerError::Garbled(why) => ServerError::Unavailable(why),
            error => error,
        })
    }

    fn held_or_traded(&self) -> Result<Secret, ServerError> {
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        let now = (self.clock)();
        if let Some(current) = &held.current
            && now + MARGIN < current.expires
        {
            return Ok(current.access.clone());
        }
        held.current = None;
        let refresh = self.keep.read()?;
        if let Some((refused, why)) = &held.refused
            && *refused == refresh
        {
            return Err(why.clone());
        }
        match tokens::refresh(&*self.http, &self.client, &refresh) {
            Ok(tokens) => {
                let from = match tokens.refresh.filter(|new| *new != refresh) {
                    None => Some(refresh),
                    Some(new) => match self.keep.replace(&refresh, &new) {
                        Ok(true) => Some(new),
                        // What was traded is no longer what is kept: the token is good for this
                        // request, and the next goes by what is kept then.
                        Ok(false) => None,
                        // A service that hands out a new refresh token keeps the old one good for a
                        // while: one that couldn't be kept now is handed out again by a later trade.
                        Err(_) => Some(refresh),
                    },
                };
                held.refused = None;
                // Dated from before it was asked for, so it is never taken to last longer than it does.
                let expires = now.saturating_add(tokens.lasts).unwrap_or(now);
                held.current = from.map(|from| Current { access: tokens.access.clone(), expires, from });
                Ok(tokens.access)
            }
            Err(error) => {
                if matches!(error, ServerError::SignInRefused(_)) {
                    held.refused = Some((refresh, error.clone()));
                }
                Err(error)
            }
        }
    }

    /// A service turned `token` down as no longer good: it isn't handed out again, and the next
    /// request trades for a new one. Many requests that carried it make one trade between them.
    pub fn rejected(&self, token: &Secret) {
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        if held.current.as_ref().is_some_and(|current| current.access == *token) {
            held.current = None;
        }
    }

    /// A service turned `token` down as not letting Ore do what it asked: whether the person has
    /// signed in again since it was traded for, perhaps allowing more. `token` is let go then, and
    /// the next request trades the refresh token kept now; otherwise the refusal stands. A token
    /// already let go was too, so the next request carries another.
    pub fn renewed_since(&self, token: &Secret) -> bool {
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(current) = held.current.as_ref().filter(|current| current.access == *token) else {
            return true;
        };
        let renewed = self.keep.read().is_ok_and(|kept| kept != current.from);
        if renewed {
            held.current = None;
        }
        renewed
    }
}

#[cfg(test)]
mod tests;
