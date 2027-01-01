//! The access tokens an account's requests carry: one held in memory while it lasts, and a new one
//! traded for the account's refresh token, by the client it was handed to ([`Grant`]), when it is about
//! to run out or a service turns it down.

use std::sync::{Arc, Mutex, PoisonError};

use jiff::{SignedDuration, Timestamp};
use ore_core::{Secret, ServerError};
use ore_net::Http;

use crate::{Client, tokens};

/// What tells the time: the app's clock, or a test's.
pub type Clock = Arc<dyn Fn() -> Timestamp + Send + Sync>;

/// What an account stays signed in by: the refresh token its service handed out, and the client it was
/// handed to, which alone may trade it (RFC 6749 §6).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grant {
    pub client: Client,
    pub refresh: Secret,
}

/// Where an account's grant is kept: the system's credential store.
pub trait Keep: Send + Sync {
    /// The grant kept now. One changed there (the person signed in again, perhaps through another
    /// client) is the one the next trade uses.
    fn read(&self) -> Result<Grant, ServerError>;

    /// Keeps `new`, which the service handed out in place of the refresh token of `old`, as one step
    /// among whatever else changes what is kept: where another is kept by then (the person signed in
    /// again while `old` was traded), or none (the account was removed), it stays so, and false says
    /// so.
    fn replace(&self, old: &Grant, new: &Secret) -> Result<bool, ServerError>;
}

/// How long before it runs out an access token is traded for a new one: time for a request that
/// carries it to arrive.
const MARGIN: SignedDuration = SignedDuration::from_secs(60);

/// How long a refresh token's refusal stands for whatever else asks with it: time for all that was
/// under way for the account, which finds its access token run out at about the same moment, to
/// hear of it from one trade. No longer, as a refusal may pass with nothing new kept (an account
/// locked for a while, a network its organization lets no one in from): this is over well before
/// the account's syncing tries again on its own ([`ServerError::pause_after`]), and before the
/// person can put right what they were told of and get their mail, so either really asks.
const REFUSAL_STANDS: SignedDuration = SignedDuration::from_secs(5);

/// Hands an account's requests an access token, trading for a new one as needed. Shared by
/// whatever asks the account's services (its worker, its sending): one trade at a time, which the
/// others wait for and share.
pub struct AccessTokens {
    http: Arc<dyn Http>,
    keep: Box<dyn Keep>,
    clock: Clock,
    held: Mutex<Held>,
}

#[derive(Default)]
struct Held {
    /// The access token handed out.
    current: Option<Current>,
    /// The grant the service last turned down.
    refused: Option<Refused>,
}

/// An access token handed out, with when it runs out and the grant it was traded for.
struct Current {
    access: Secret,
    expires: Timestamp,
    from: Grant,
}

/// A grant the service turned down: why, and when it said so.
struct Refused {
    grant: Grant,
    why: ServerError,
    at: Timestamp,
}

impl Refused {
    /// Whether it answers for `grant` at `now` too. A clock set back since says nothing of how
    /// long ago it was.
    fn stands(&self, grant: &Grant, now: Timestamp) -> bool {
        self.grant == *grant && (self.at..self.at + REFUSAL_STANDS).contains(&now)
    }
}

impl AccessTokens {
    pub fn new(http: Arc<dyn Http>, keep: impl Keep + 'static, clock: Clock) -> Self {
        Self { http, keep: Box::new(keep), clock, held: Mutex::default() }
    }

    /// What time it is, by the clock tokens run out by.
    pub fn now(&self) -> Timestamp {
        (self.clock)()
    }

    /// An access token for a request now: the one held while it lasts, or one traded for the
    /// grant kept. Whatever keeps one from being had stops everything asked for the account
    /// ([`ServerError::stops_all`]), never the one request alone: that says nothing of what was asked.
    pub fn token(&self) -> Result<Secret, ServerError> {
        self.held_or_traded().map_err(|error| match error {
            ServerError::Refused(why) | ServerError::Garbled(why) => ServerError::Unavailable(why),
            error => error,
        })
    }

    fn held_or_traded(&self) -> Result<Secret, ServerError> {
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        let now = self.now();
        if let Some(current) = &held.current
            && now + MARGIN < current.expires
        {
            return Ok(current.access.clone());
        }
        held.current = None;
        let grant = self.keep.read()?;
        if let Some(refused) = held.refused.as_ref().filter(|refused| refused.stands(&grant, now)) {
            return Err(refused.why.clone());
        }
        match tokens::refresh(&*self.http, &grant.client, &grant.refresh) {
            Ok(tokens) => {
                let from = match tokens.refresh.filter(|new| *new != grant.refresh) {
                    None => Some(grant),
                    Some(new) => match self.keep.replace(&grant, &new) {
                        Ok(true) => Some(Grant { refresh: new, ..grant }),
                        // What was traded is no longer what is kept: the token is good for this
                        // request, and the next goes by what is kept then.
                        Ok(false) => None,
                        // A service that hands out a new refresh token keeps the old one good for a
                        // while: one that couldn't be kept now is handed out again by a later trade.
                        Err(_) => Some(grant),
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
                    held.refused = Some(Refused { grant, why: error.clone(), at: self.now() });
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
    /// the next request trades the grant kept now; otherwise the refusal stands. A token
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
