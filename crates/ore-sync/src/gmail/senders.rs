//! The addresses a Gmail account sends from: its own, and those Gmail lets it send as, which the
//! person adds and verifies in Gmail's settings. They are read with the account's mailboxes. One is
//! checked again before mail goes from it, as Gmail sends mail from an address the account can't
//! send as (no longer, or not yet) from the account's own instead, without a word.

use ore_core::{SenderAlias, ServerError, same_email};
use serde::Deserialize;

use super::api::{Api, cost};

/// What Gmail says of an address the account sends as.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SendAs {
    send_as_email: String,
    display_name: Option<String>,
    /// Where replies to mail sent from it go; empty or absent when Gmail adds no Reply-To.
    reply_to_address: Option<String>,
    is_primary: Option<bool>,
    /// The one address new mail goes from.
    is_default: Option<bool>,
    /// False for another mailbox the account sends as (a shared support@); true when absent.
    treat_as_alias: Option<bool>,
    /// "pending" while its owner hasn't confirmed it, when Gmail sends from the account's own
    /// address instead. An address that needed no confirmation may say nothing.
    verification_status: Option<String>,
}

impl SendAs {
    fn is_primary(&self) -> bool {
        self.is_primary == Some(true)
    }

    fn is_pending(&self) -> bool {
        self.verification_status.as_deref() == Some("pending")
    }

    /// The address as one the account sends from. Its own goes out under the name the person gave the
    /// account in Ore, and is theirs whatever Gmail says of aliases.
    fn alias(self) -> SenderAlias {
        let is_primary = self.is_primary();
        let name = self.display_name.filter(|_| !is_primary).unwrap_or_default();
        SenderAlias {
            email: self.send_as_email,
            name: name.trim().to_owned(),
            reply_to: self.reply_to_address.unwrap_or_default().trim().to_owned(),
            is_own: is_primary || self.treat_as_alias.unwrap_or(true),
        }
    }
}

/// The addresses Gmail lets the account send from: every one it sends as but those still pending, the
/// one new mail goes from first.
pub(super) fn listed(api: &Api) -> Result<Vec<SenderAlias>, ServerError> {
    let mut listed = send_as(api)?;
    listed.retain(|entry| !entry.is_pending());
    listed.sort_by_key(|entry| (entry.is_default != Some(true), !entry.is_primary()));
    Ok(listed.into_iter().map(SendAs::alias).collect())
}

/// Refuses mail from `from` when Gmail wouldn't send it from there: an address the account doesn't
/// send as, or one still pending. A list Gmail won't give, but goes on serving, can't say that
/// the address is wrong, and refuses nothing.
pub(super) fn confirm(api: &Api, from: &str) -> Result<(), ServerError> {
    let listed = match send_as(api) {
        Ok(listed) => listed,
        Err(error) if error.stops_all() => return Err(error),
        Err(_) => return Ok(()),
    };
    match listed.iter().find(|entry| same_email(&entry.send_as_email, from)) {
        Some(entry) if !entry.is_pending() => Ok(()),
        Some(_) => Err(ServerError::Refused(format!(
            "Gmail hasn’t verified {from} for this account yet. Verify it in Gmail’s settings, then try again."
        ))),
        None => Err(ServerError::Refused(format!("This Gmail account no longer sends from {from}."))),
    }
}

/// Every address the account sends as, its own among them: a list without it isn't the
/// account's, and isn't taken to say it sends as nothing else.
fn send_as(api: &Api) -> Result<Vec<SendAs>, ServerError> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Listed {
        send_as: Option<Vec<SendAs>>,
    }
    let garbled = || ServerError::Garbled("Gmail sent no list of the addresses this account sends from.".to_owned());
    let listed: Listed = api.get("/settings/sendAs", cost::SEND_AS)?.ok_or_else(garbled)?;
    let listed = listed.send_as.unwrap_or_default();
    if listed.iter().any(SendAs::is_primary) { Ok(listed) } else { Err(garbled()) }
}

#[cfg(test)]
mod tests;
