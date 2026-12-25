//! What stands for some bytes, to tell them from others by.

/// The FNV-1a hash of `bytes`: it is kept from one Ore to the next, which the standard library's isn't
/// made for.
pub(crate) fn fnv_1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3))
}
