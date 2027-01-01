//! A web service's sign-in server, and what Ore is registered there as: by whoever made Ore, or by the
//! person themselves.

use ore_core::Secret;

/// Where a service signs people in and hands out tokens, and the client registered there that Ore asks
/// as.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Client {
    /// What people know the service as, in what they are told of it: “Google”.
    pub service: &'static str,
    /// The page the person signs in on.
    pub authorize: String,
    /// Where codes and refresh tokens are traded for tokens.
    pub token: String,
    /// The client's id with the service.
    pub id: String,
    /// What Google calls the secret of a desktop app's client, which its token server asks for. It
    /// proves nothing of who asks, as whatever computer the client is used on has it: what proves
    /// that the Ore trading a code is the one that asked for it is [`Pkce`](crate::Pkce).
    pub secret: Option<Secret>,
    /// What Ore asks to be let do.
    pub scopes: Vec<String>,
    /// The one of them that lets Ore at the mail, which no account can do without, where the page
    /// has the person choose among them. None where they allow all or nothing.
    pub mail_scope: Option<String>,
}
