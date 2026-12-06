//! Asking Microsoft Graph on an account's behalf, and what its refusals mean for the account
//! ([`ServerError`]).

use ore_core::{Secret, ServerError};
use ore_net::{FetchError, Http, Request, Response};
use ore_oauth::Identity;
use serde::Deserialize;
use serde::de::DeserializeOwned;

/// Where Graph answers, and the version of it Ore speaks.
const ROOT: &str = "https://graph.microsoft.com/v1.0";

/// Codes Graph gives a request a person who signed in didn't allow Ore to make.
const DENIED: [&str; 3] = ["ErrorAccessDenied", "AccessDenied", "Authorization_RequestDenied"];
/// Codes Graph gives an account it keeps no mailbox of: a work account whose organization keeps
/// its mail elsewhere, or none.
const NO_MAILBOX: [&str; 2] = ["MailboxNotEnabledForRESTAPI", "MailboxNotSupportedForRESTAPI"];

/// Who `access` lets Ore in as: see [`super::who`].
pub(super) fn who(http: &dyn Http, access: &Secret) -> Result<Identity, ServerError> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Me {
        display_name: Option<String>,
        mail: Option<String>,
        user_principal_name: Option<String>,
    }
    let request = Request::get(format!("{ROOT}/me?$select=displayName,mail,userPrincipalName"))
        .header("Authorization", format!("Bearer {}", access.expose()));
    let response = http.send(&request).map_err(unanswered)?;
    let me: Me = match found(response)? {
        Some(body) => read(&body)?,
        None => return Err(ServerError::Refused("Microsoft didn’t say who signed in.".to_owned())),
    };
    let address = |name: Option<String>| name.map(|name| name.trim().to_owned()).filter(|name| name.contains('@'));
    Ok(Identity {
        email: address(me.mail).or_else(|| address(me.user_principal_name)),
        name: me.display_name.map(|name| name.trim().to_owned()).filter(|name| !name.is_empty()),
    })
}

/// `body`, JSON Graph answered, read as `T`.
pub(super) fn read<T: DeserializeOwned>(body: &[u8]) -> Result<T, ServerError> {
    serde_json::from_slice(body)
        .map_err(|_| ServerError::Garbled("Outlook answered in a way Ore couldn’t read.".to_owned()))
}

/// What `response` brought: what Graph said when it did as asked; none when it has nothing there,
/// or no longer knows the delta round asked on.
pub(super) fn found(response: Response) -> Result<Option<Vec<u8>>, ServerError> {
    let said = said(&response.body);
    let code = said.as_ref().map_or("", |said| said.code.as_str());
    match response.status {
        200..=299 => Ok(Some(response.body)),
        _ if is_expired(response.status, code) => Ok(None),
        404 if !NO_MAILBOX.contains(&code) => Ok(None),
        status => Err(refusal(status, said)),
    }
}

/// How Graph says why it turned a request down (OData's JSON error format).
#[derive(Deserialize)]
struct Refusal {
    error: Said,
}

#[derive(Deserialize)]
struct Said {
    #[serde(default)]
    code: String,
    #[serde(default)]
    message: String,
}

fn said(body: &[u8]) -> Option<Said> {
    serde_json::from_slice::<Refusal>(body).ok().map(|refusal| refusal.error)
}

/// Whether Graph no longer knows the delta round a request went on with: it forgot the round, or
/// the folder's changes since outgrew it.
fn is_expired(status: u16, code: &str) -> bool {
    status == 410
        || ["syncStateNotFound", "syncStateInvalid", "resyncRequired"].iter().any(|c| c.eq_ignore_ascii_case(code))
}

/// What Graph turning a request down with `status`, saying `said`, means for the account.
fn refusal(status: u16, said: Option<Said>) -> ServerError {
    let code = said.as_ref().map_or("", |said| said.code.as_str());
    let message = said.as_ref().map(|said| said.message.trim()).filter(|message| !message.is_empty());
    let why = |otherwise: String| message.map_or(otherwise, str::to_owned);
    match status {
        401 => ServerError::SignInRefused("Microsoft no longer lets Ore reach this account’s mail.".to_owned()),
        // The person didn't allow Ore all it asked for when they signed in.
        403 if DENIED.contains(&code) => ServerError::SignInRefused(
            "Microsoft didn’t let Ore read and organize this account’s mail: sign in again, and allow it.".to_owned(),
        ),
        429 => ServerError::RateLimited("Outlook asked Ore to slow down for a while.".to_owned()),
        _ if NO_MAILBOX.contains(&code) => ServerError::Refused(
            "This account has no Outlook mailbox Ore can reach: its organization keeps its mail elsewhere.".to_owned(),
        ),
        500.. => ServerError::Unavailable(why(format!("Outlook isn’t answering right now ({status})."))),
        _ => ServerError::Refused(why(format!("Outlook answered {status}."))),
    }
}

/// No answer from Graph: Outlook unavailable for now; an answer longer than Ore reads, refused.
pub(super) fn unanswered(error: FetchError) -> ServerError {
    match error {
        FetchError::TooLarge => ServerError::Refused("Outlook’s answer is larger than Ore reads.".to_owned()),
        error => ServerError::Unavailable(error.to_string()),
    }
}

#[cfg(test)]
mod tests;
