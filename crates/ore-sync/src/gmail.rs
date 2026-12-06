//! Gmail, through Google's API: the client Ore is at Google, which people sign in to Gmail with.

use ore_oauth::Client;

/// Google's page people sign in on.
const AUTHORIZE: &str = "https://accounts.google.com/o/oauth2/v2/auth";
/// Where Google trades codes and refresh tokens for access tokens.
const TOKEN: &str = "https://oauth2.googleapis.com/token";
/// Where Google ends a grant.
const REVOKE: &str = "https://oauth2.googleapis.com/revoke";
/// What Ore asks Google to let it do: say who signed in, and by what name, and read, send and
/// file their mail. Mail deleted from Gmail goes to its Trash, which Gmail empties itself.
const SCOPES: [&str; 4] = ["openid", "email", "profile", "https://www.googleapis.com/auth/gmail.modify"];

/// The client Ore is at Google, registered there as a desktop app with `id`, and the `secret`
/// Google gave it, when it gave one.
pub fn client(id: String, secret: Option<String>) -> Client {
    Client {
        authorize: AUTHORIZE.to_owned(),
        token: TOKEN.to_owned(),
        revoke: Some(REVOKE.to_owned()),
        id,
        secret,
        scopes: SCOPES.map(str::to_owned).to_vec(),
    }
}
