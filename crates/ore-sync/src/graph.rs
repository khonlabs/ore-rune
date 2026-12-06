//! Outlook.com and Microsoft 365, through Microsoft Graph: the client Ore is at Microsoft, which
//! people sign in to Outlook with, and who signed in.

mod api;

use ore_core::{Secret, ServerError};
use ore_net::Http;
use ore_oauth::{Client, Identity};

/// Microsoft's page people sign in on, for work, school and personal accounts alike.
const AUTHORIZE: &str = "https://login.microsoftonline.com/common/oauth2/v2.0/authorize";
/// Where Microsoft trades codes and refresh tokens for access tokens.
const TOKEN: &str = "https://login.microsoftonline.com/common/oauth2/v2.0/token";
/// What Ore asks Microsoft to let it do: keep the account signed in, say who signed in, and read,
/// file and send their mail.
const SCOPES: [&str; 5] = ["openid", "offline_access", "User.Read", "Mail.ReadWrite", "Mail.Send"];

/// The client Ore is at Microsoft, registered there as a public client (a desktop app) with `id`.
/// It has no secret, and Microsoft has no way for an app to end its own grant: the person removes
/// Ore from their account's app permissions.
pub fn client(id: String) -> Client {
    Client {
        authorize: AUTHORIZE.to_owned(),
        token: TOKEN.to_owned(),
        revoke: None,
        id,
        secret: None,
        scopes: SCOPES.map(str::to_owned).to_vec(),
    }
}

/// Who the access token `access` lets Ore in as, as Graph says: the account's mail address, or its
/// sign-in name where it has none, and its name. A work account's sign-in name, which its ID token
/// gives, needn't be its mail address.
pub fn who(http: &dyn Http, access: &Secret) -> Result<Identity, ServerError> {
    api::who(http, access)
}

#[cfg(test)]
mod tests;
