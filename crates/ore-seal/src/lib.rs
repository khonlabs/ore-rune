//! Text that only a code opens. Every copy of Ore can carry what is for a few people alone, sealed
//! ([`Sealed`]): without the code it is noise, and Ore holds no trace of the code to compare a guess
//! with. A release seals with the example `seal`; Ore opens with what the person types.
//!
//! The code is stretched into a key by PBKDF2-HMAC-SHA-256 (RFC 8018), slow on purpose, and the text
//! is encrypted under it by AES-256-GCM (NIST SP 800-38D), which also tells a wrong code from the right
//! one. Whoever has a copy can guess codes at leisure, so what holds is a code nobody guesses, and
//! whoever was given it has what it opens for good: taking that back is done where it is good for
//! something, never here.

#![forbid(unsafe_code)]

use std::fmt;
use std::num::NonZeroU32;
use std::str::FromStr;

use aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use aws_lc_rs::pbkdf2;
use aws_lc_rs::rand::{self, SystemRandom};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ore_core::Secret;

/// What written sealed text begins with: how all after it was made, so that a later way can tell its
/// own from this one's.
const VERSION: &str = "v1.";

/// How many times over a code is hashed: what OWASP asks of PBKDF2-HMAC-SHA-256
/// (<https://cheatsheetseries.owasp.org/cheatsheets/Password_Storage_Cheat_Sheet.html>), a fraction of a
/// second for the one who has the code.
const ROUNDS: NonZeroU32 = NonZeroU32::new(600_000).expect("more than none");

const SALT_LEN: usize = 16;
const KEY_LEN: usize = 32;

/// Text sealed with a code. Written, it is a word of ASCII, for an environment variable to carry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sealed {
    salt: [u8; SALT_LEN],
    nonce: [u8; NONCE_LEN],
    /// The text encrypted, with the tag that tells whether a key is its own.
    encrypted: Vec<u8>,
}

impl Sealed {
    /// `text`, sealed with `code`: each time differently.
    pub fn new(text: &str, code: &Secret) -> Self {
        let (salt, nonce) = (random::<SALT_LEN>(), random::<NONCE_LEN>());
        let mut encrypted = text.as_bytes().to_vec();
        #[expect(clippy::expect_used, reason = "only text of many gigabytes is too long to encrypt")]
        key(code, &salt)
            .seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::from(VERSION), &mut encrypted)
            .expect("the text is short enough");
        Self { salt, nonce, encrypted }
    }

    /// The text, opened with `code`; none when it was sealed with another. Slow on purpose, so never
    /// on the thread of the window.
    pub fn open(&self, code: &Secret) -> Option<Secret> {
        let mut opened = self.encrypted.clone();
        let text = key(code, &self.salt)
            .open_in_place(Nonce::assume_unique_for_key(self.nonce), Aad::from(VERSION), &mut opened)
            .ok()?;
        let len = text.len();
        opened.truncate(len);
        String::from_utf8(opened).ok().map(Secret::new)
    }
}

/// Bytes nobody can foretell.
fn random<const N: usize>() -> [u8; N] {
    #[expect(clippy::expect_used, reason = "every platform Ore is built on gives random bytes")]
    rand::generate(&SystemRandom::new()).expect("the system gives random bytes").expose()
}

/// The key `code` is stretched into with `salt`.
fn key(code: &Secret, salt: &[u8; SALT_LEN]) -> LessSafeKey {
    let mut bytes = [0; KEY_LEN];
    pbkdf2::derive(pbkdf2::PBKDF2_HMAC_SHA256, ROUNDS, salt, code.expose().as_bytes(), &mut bytes);
    #[expect(clippy::expect_used, reason = "the key is as long as AES-256 takes")]
    LessSafeKey::new(UnboundKey::new(&AES_256_GCM, &bytes).expect("a key of 32 bytes"))
}

impl fmt::Display for Sealed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let bytes = [&self.salt[..], &self.nonce, &self.encrypted].concat();
        write!(f, "{VERSION}{}", URL_SAFE_NO_PAD.encode(bytes))
    }
}

/// What isn't sealed text, or was sealed by an Ore newer than this one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotSealed;

impl FromStr for Sealed {
    type Err = NotSealed;

    fn from_str(written: &str) -> Result<Self, NotSealed> {
        let bytes =
            written.strip_prefix(VERSION).and_then(|bytes| URL_SAFE_NO_PAD.decode(bytes).ok()).ok_or(NotSealed)?;
        let (&salt, rest) = bytes.split_first_chunk().ok_or(NotSealed)?;
        let (&nonce, encrypted) = rest.split_first_chunk().ok_or(NotSealed)?;
        if encrypted.len() < AES_256_GCM.tag_len() {
            return Err(NotSealed);
        }
        Ok(Self { salt, nonce, encrypted: encrypted.to_vec() })
    }
}

#[cfg(test)]
mod tests;
