//! Why Google turned a request down, in the one JSON format all its APIs say it in, and what that is
//! about: the request itself, all the account asks for a while ([`Limit::Requests`]), the mail it
//! sends alone ([`Limit::Sending`]), or Ore not being let in.
//!
//! <https://developers.google.com/workspace/gmail/api/guides/handle-errors>.

use jiff::Timestamp;
use serde::Deserialize;

/// Why Google turns down a request when an account asks too much too fast.
const THROTTLED: [&str; 4] = ["rateLimitExceeded", "userRateLimitExceeded", "dailyLimitExceeded", "quotaExceeded"];

/// Why Google turns down a request the person didn't allow Ore when they signed in.
const NOT_ALLOWED: [&str; 2] = ["insufficientPermissions", "ACCESS_TOKEN_SCOPE_INSUFFICIENT"];

/// Why Google turns down all a client asks of an account, whatever it is: the account's
/// administrator lets no such app in, or the client isn't one of the API's. Signing in again
/// changes neither, so the account waits, as for a service that is down, and says why.
const SHUT_OUT: [&str; 3] = ["domainPolicy", "accessNotConfigured", "SERVICE_DISABLED"];

/// Why Google gives a request up over another at the same thing at once, which it may not meet
/// again.
const ABORTED: [&str; 2] = ["aborted", "ABORTED"];

/// What Google's word on too much mail having been sent holds, and no other does.
const OF_SENDING: &str = "mail sending";
/// What comes before the moment Google may be asked again, where its word on being asked too much
/// says when.
const UNTIL: &str = "retry after ";

/// What of an account's an API turned a request down for having too much of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Limit {
    /// All it asks: nothing more is to be before `until`, where Google says when.
    Requests { until: Option<Timestamp> },
    /// The mail it sends: it may send no more for up to a day, while all else is answered as ever.
    Sending,
}

/// What a request turned down with `status` and `body` was turned down for having too much of; none
/// when that isn't why.
pub(crate) fn limit(status: u16, body: &[u8]) -> Option<Limit> {
    let said = match status {
        429 => reasons(body),
        403 => Some(reasons(body).filter(|said| said.has_any(&THROTTLED))?),
        _ => return None,
    };
    let message = said.map(|said| said.message.to_ascii_lowercase()).unwrap_or_default();
    Some(if message.contains(OF_SENDING) { Limit::Sending } else { Limit::Requests { until: until(&message) } })
}

/// The moment `message` says Google may be asked again, in lower case: “user-rate limit exceeded.
/// retry after 2026-12-24t09:30:00.000z”.
fn until(message: &str) -> Option<Timestamp> {
    let (_, said) = message.split_once(UNTIL)?;
    said.split_whitespace().next()?.trim_end_matches(['.', ')']).to_ascii_uppercase().parse().ok()
}

/// Why Google turned a request down, by what `body` says; none when it said nothing Ore reads.
pub(crate) fn reasons(body: &[u8]) -> Option<Said> {
    serde_json::from_slice::<Refusal>(body).ok().map(|refusal| refusal.error)
}

/// Whether Google turned a request down, by what its `body` says, as one the person didn't allow
/// Ore when they signed in.
pub(crate) fn is_not_allowed(body: &[u8]) -> bool {
    reasons(body).is_some_and(|said| said.has_any(&NOT_ALLOWED))
}

/// How Google says why it turned a request down (Google's JSON error format).
#[derive(Deserialize)]
struct Refusal {
    error: Said,
}

#[derive(Deserialize)]
pub(crate) struct Said {
    #[serde(default)]
    pub message: String,
    /// What kind of failure it is, in one of the words all of Google's APIs share (`ABORTED`).
    #[serde(default)]
    status: String,
    #[serde(default)]
    errors: Vec<Reason>,
    /// Where newer APIs give their reasons.
    #[serde(default)]
    details: Vec<Reason>,
}

#[derive(Deserialize)]
struct Reason {
    #[serde(default)]
    reason: String,
}

impl Said {
    /// Whether one of the reasons given is among `reasons`.
    pub fn has_any(&self, reasons: &[&str]) -> bool {
        self.errors.iter().chain(&self.details).any(|given| reasons.contains(&given.reason.as_str()))
    }

    /// Whether it shuts Ore out of the account, whatever it asks.
    pub fn shuts_out(&self) -> bool {
        self.has_any(&SHUT_OUT)
    }

    /// Whether the request met another at the same thing, and may not the next time.
    pub fn is_aborted(&self) -> bool {
        ABORTED.contains(&self.status.as_str()) || self.has_any(&ABORTED)
    }
}

#[cfg(test)]
mod tests;
