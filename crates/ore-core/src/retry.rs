//! How long to wait before trying a server again after a try failed for a reason that passes (no
//! connection, a server busy or down): longer after each, so a server out of reach isn't asked
//! over and over, but never longer than an hour.

use jiff::SignedDuration;

/// The first wait before another try; each failed try doubles it, up to [`LONGEST_WAIT`].
const FIRST_WAIT: SignedDuration = SignedDuration::from_secs(15);

/// The longest wait between tries: however long a server stays out of reach, it is tried again
/// every hour.
const LONGEST_WAIT: SignedDuration = SignedDuration::from_hours(1);

/// How long to wait after `tries` tries that failed for a reason that passes: 15 seconds after the
/// first, doubling with each, up to an hour.
pub(crate) fn wait_after(tries: u32) -> SignedDuration {
    let doublings = tries.saturating_sub(1).min(8);
    (FIRST_WAIT * (1_i32 << doublings)).min(LONGEST_WAIT)
}

#[cfg(test)]
mod tests;
