//! What an account signs in with, kept so that it never lingers or shows: from the field the
//! person types it in, through the sign-in that tries it, to the credential store that keeps it.

use std::fmt;

use zeroize::Zeroizing;

/// A password or other secret. Its text is wiped from memory once it is dropped, and never shows
/// in a debug print.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Secret(Zeroizing<String>);

impl Secret {
    pub fn new(text: impl Into<String>) -> Self {
        Self(Zeroizing::new(text.into()))
    }

    /// The text itself, for the server that asks for it.
    pub fn expose(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(…)")
    }
}

#[cfg(test)]
mod tests;
