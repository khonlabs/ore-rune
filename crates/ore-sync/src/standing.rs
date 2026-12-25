//! How a web API stands toward an account that asks it for things: taking what it is asked, or
//! having turned the account down for asking too much, which holds every request of the account's
//! back for a while ([`Standing::Held`]).

use std::time::Duration;

/// The longest a refusal holds an account's requests back where the API doesn't say how long: past
/// the minute an API counts over.
pub(crate) const LONGEST_HOLD: Duration = Duration::from_secs(64);

/// The longest a request waits for the API to take more again, before the account's syncing is told
/// to ([`ServerError::RateLimited`](ore_core::ServerError::RateLimited)).
pub(crate) const LONGEST_WAIT: Duration = LONGEST_HOLD.saturating_add(Duration::from_secs(1));

/// The longest a refusal holds them back for the API's word on how long having proved too short: it is
/// asked again as soon as it may take more.
const LONGEST_PAST_ITS_WORD: Duration = Duration::from_secs(16);

/// Whether an API is holding an account's requests back. Moments are by the account's
/// [`Timer`](crate::Timer).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Standing {
    /// It takes what it is asked.
    Clear,
    /// It turned down a request that went at or after `since` for asking too much, the `strikes`th
    /// time in a row: nothing goes before `until`. A request sent since then that the API takes
    /// clears the hold.
    Held { since: Duration, until: Duration, strikes: u32 },
}

impl Standing {
    /// How it stands once the API turned down, at `now`, a request that went at `sent`, for asking
    /// too much: held as long as it `asked` for, where it did, and longer each time in a row.
    pub fn throttled(self, sent: Duration, asked: Option<Duration>, now: Duration) -> Self {
        let strikes = match self {
            // It went before this hold began: the hold covers it already.
            Self::Held { since, .. } if sent < since => return self,
            Self::Held { strikes, .. } => strikes.saturating_add(1),
            Self::Clear => 1,
        };
        Self::Held { since: now, until: now + hold(strikes, asked, now), strikes }
    }

    /// How it stands once the API took a request that went at `sent`.
    pub fn taken(self, sent: Duration) -> Self {
        match self {
            Self::Held { since, .. } if sent >= since => Self::Clear,
            standing => standing,
        }
    }

    /// How much longer it holds everything back from `now`; none when it doesn't.
    pub fn holds(self, now: Duration) -> Option<Duration> {
        match self {
            Self::Held { until, .. } => until.checked_sub(now).filter(|left| !left.is_zero()),
            Self::Clear => None,
        }
    }
}

/// How long the API's `strikes`th refusal in a row, at `now`, holds an account back: as long as it
/// `asked`, or a second, doubling with each, up to [`LONGEST_HOLD`]. What it asked having proved too short,
/// the longer of the two. Plus part of a second, taken from the moment it came, so that copies of Ore turned
/// down together don't ask again together.
fn hold(strikes: u32, asked: Option<Duration>, now: Duration) -> Duration {
    let doubled = Duration::from_secs(1 << strikes.saturating_sub(1).min(6)).min(LONGEST_HOLD);
    let held = match asked {
        Some(asked) if strikes == 1 => asked,
        Some(asked) => asked.max(doubled.min(LONGEST_PAST_ITS_WORD)),
        None => doubled,
    };
    held + Duration::from_millis(u64::from(now.subsec_millis()))
}

#[cfg(test)]
mod tests;
