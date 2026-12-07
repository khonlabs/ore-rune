//! Proof Key for Code Exchange (RFC 7636): the sign-in page is told a hash of a secret the Ore that
//! asked holds, and only the secret itself trades the code it sends back. Another app on this
//! computer that catches the browser's return gets a code it can't use.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ore_core::Secret;
use sha2::{Digest, Sha256};

/// A verifier and its S256 challenge.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pkce {
    verifier: Secret,
    challenge: String,
}

impl Pkce {
    /// A fresh one, of 32 random bytes.
    pub fn new() -> Self {
        Self::from_verifier(Secret::new(random_text()))
    }

    pub fn from_verifier(verifier: Secret) -> Self {
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.expose().as_bytes()));
        Self { verifier, challenge }
    }

    /// What trades the code: kept by Ore, never shown to the page.
    pub fn verifier(&self) -> &Secret {
        &self.verifier
    }

    /// What the sign-in page is told.
    pub fn challenge(&self) -> &str {
        &self.challenge
    }
}

impl Default for Pkce {
    fn default() -> Self {
        Self::new()
    }
}

/// 32 random bytes written as 43 URL-safe characters: a verifier, or a sign-in's state.
pub(crate) fn random_text() -> String {
    let mut bytes = [0; 32];
    // The system's randomness is there wherever Ore runs: the window's own event loop, and the
    // standard library's hash maps, are built on it the same way.
    #[expect(clippy::expect_used, reason = "every platform Ore runs on gives random bytes")]
    getrandom::fill(&mut bytes).expect("the system gives random bytes");
    URL_SAFE_NO_PAD.encode(bytes)
}

#[cfg(test)]
mod tests;
