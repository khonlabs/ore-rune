//! Why asking an account's server something failed: what each kind of failure stops, and for how long.

use std::borrow::Cow;
use std::{fmt, mem};

use jiff::SignedDuration;

/// Why talking to an account's server failed, each with what to tell the person, as a sentence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServerError {
    /// The server couldn't be reached or couldn't serve Ore for now: no connection, no answer in
    /// time, a server down or too busy. Stops everything until the way is open again.
    Unavailable(String),
    /// The server asked Ore to slow down. Stops everything for a while.
    RateLimited(String),
    /// The server turned down the account's credentials, or they no longer let Ore in. Stops
    /// everything for longer: the person may have to sign in again.
    SignInRefused(String),
    /// Ore has no credentials for the account. Nothing is tried until the person gives some.
    NoCredentials,
    /// The server won't do what was asked, ever. Only that fails.
    Refused(String),
    /// The server won't take a message for these of its recipients, never none, however often it is
    /// asked: it went to no one. Only that message fails.
    RecipientsRefused(Vec<TurnedDown>),
    /// The server won't take a message for these of its recipients, never none, for now, as one that has
    /// a stranger's mail wait does: it went to no one. Only that message waits, and may go later.
    RecipientsPutOff(Vec<TurnedDown>),
    /// The server answered in a way Ore couldn't make sense of. Only what was asked fails.
    Garbled(String),
}

/// A recipient a server won't take a message for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TurnedDown {
    /// The address, as the server was told it: a domain beyond ASCII as its A-labels.
    pub address: String,
    /// What the server said: `550 5.1.1 No such user`.
    pub said: String,
}

impl ServerError {
    /// Whether it stops everything asked of the server, not only what failed.
    pub fn stops_all(&self) -> bool {
        match self {
            Self::Unavailable(_) | Self::RateLimited(_) | Self::SignInRefused(_) | Self::NoCredentials => true,
            Self::Refused(_) | Self::RecipientsRefused(_) | Self::RecipientsPutOff(_) | Self::Garbled(_) => false,
        }
    }

    /// Whether it is the server's own answer to what was asked, and to nothing else: it was reached, and
    /// won't, or can't. What makes no sense came from something on the way, more likely than not.
    pub fn is_an_answer(&self) -> bool {
        !self.stops_all() && !matches!(self, Self::Garbled(_))
    }

    /// Whether the same thing asked again later may be done, with nothing of it changed.
    pub fn may_pass(&self) -> bool {
        self.stops_all() || matches!(self, Self::RecipientsPutOff(_))
    }

    /// Whether the server didn't let Ore in: the account's credentials were turned down, or there
    /// are none. Only the person signing in again moves it on.
    pub fn wants_sign_in(&self) -> bool {
        matches!(self, Self::SignInRefused(_) | Self::NoCredentials)
    }

    /// A change set named a mailbox the server doesn't list, even once listed again.
    pub fn unlisted() -> Self {
        Self::Garbled("The server sent mail filed in a mailbox it doesn’t list.".to_owned())
    }

    /// Whether it is the same kind of failure as `other`, whatever each says.
    pub fn is_like(&self, other: &Self) -> bool {
        mem::discriminant(self) == mem::discriminant(other)
    }

    /// How long syncing pauses after the `failures`th failure like this one in a row: from the
    /// first wait, doubling with each, up to the longest.
    pub fn pause_after(&self, failures: u32) -> SignedDuration {
        let (first, longest) = match self {
            Self::RateLimited(_) => (SignedDuration::from_mins(2), SignedDuration::from_mins(30)),
            Self::SignInRefused(_) => (SignedDuration::from_mins(15), SignedDuration::from_hours(6)),
            _ => (SignedDuration::from_secs(30), SignedDuration::from_mins(10)),
        };
        // Ten doublings take every first wait past its longest.
        let doublings = failures.saturating_sub(1).min(10);
        (first * (1_i32 << doublings)).min(longest)
    }
}

impl fmt::Display for ServerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable(why)
            | Self::RateLimited(why)
            | Self::SignInRefused(why)
            | Self::Refused(why)
            | Self::Garbled(why) => f.write_str(&sentence(why)),
            Self::NoCredentials => f.write_str("Ore isn’t signed in to this account."),
            Self::RecipientsRefused(refused) => {
                write!(f, "The server won’t take mail for {}", sentence(&each(refused)))
            }
            Self::RecipientsPutOff(put_off) => write!(f, "The server put off mail for {}", sentence(&each(put_off))),
        }
    }
}

/// `why` with its full stop: a server's own words often come without one, and another sentence may
/// follow.
fn sentence(why: &str) -> Cow<'_, str> {
    let why = why.trim_end();
    if why.is_empty() || why.ends_with(['.', '!', '?', '…']) { why.into() } else { format!("{why}.").into() }
}

/// Each of `recipients` with what the server said to it.
fn each(recipients: &[TurnedDown]) -> String {
    let each = recipients.iter().map(|TurnedDown { address, said }| format!("{address}: {said}"));
    each.collect::<Vec<_>>().join("; ")
}

impl std::error::Error for ServerError {}

#[cfg(test)]
mod tests;
