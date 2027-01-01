//! Signing Ore in to the web services accounts are kept on, by OAuth 2.0 for native apps
//! (RFC 8252).
//!
//! The person signs in on the service's own page, in their browser ([`Authorization`]): Ore never
//! sees their password. The page sends the browser back to Ore on this computer, at an address only
//! Ore listens on ([`Loopback`]), with a code that, with a proof only the Ore that asked holds
//! ([`Pkce`]), is traded for tokens ([`exchange`]). The refresh token is the account's secret, kept
//! in the system's credential store; the access tokens it is traded for in turn ([`refresh`]), by the
//! client it was handed to ([`Grant`]), are held in memory for as long as each lasts, and handed to
//! every request ([`AccessTokens`]). One
//! sign-in, from the page to the refresh token, is a [`SignIn`].

#![forbid(unsafe_code)]

mod access;
mod authorization;
mod client;
mod form;
mod loopback;
mod pkce;
mod refusal;
mod sign_in;
#[cfg(test)]
mod testing;
mod tokens;

pub use access::{AccessTokens, Clock, Grant, Keep};
pub use authorization::{Authorization, Purpose, SignInError};
pub use client::Client;
pub use loopback::{Loopback, Stopper};
pub use pkce::Pkce;
pub use sign_in::{Granted, SignIn, SignedIn};
pub use tokens::{Identity, Tokens, exchange, refresh, revoke};
