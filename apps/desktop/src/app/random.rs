//! What makes the things made here their own wherever they are copied: the system's randomness,
//! as the numbers and stamps ids are made of.

use ore_core::{Stamp, Timestamp};

/// A random number, for the ids of events and video calls made here.
pub(crate) fn random_number() -> u128 {
    u128::from_le_bytes(random_bytes())
}

/// 16 random bytes, for the ids a draft or a message sent has everywhere it is copied.
pub(super) fn random_bytes() -> [u8; 16] {
    let mut bytes = [0; 16];
    // The system's randomness is there wherever Ore runs: the window's own event loop, and the
    // standard library's hash maps, are built on it the same way.
    #[expect(clippy::expect_used, reason = "every platform Ore runs on gives random bytes")]
    getrandom::fill(&mut bytes).expect("the system gives random bytes");
    bytes
}

/// What makes mail written at `date` its own wherever it is copied: that date, which its Date
/// header says, and a random number its Message-ID and MIME boundaries are made of.
pub(super) fn stamp(date: Timestamp) -> Stamp {
    Stamp { date, unique: random_number() }
}
