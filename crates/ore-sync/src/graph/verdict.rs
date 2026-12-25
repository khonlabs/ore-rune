//! What Graph's answer to a request comes to, by its status and the code it gives
//! ([`judge`]): done, nothing there, or why not and whether another try may do better. Most
//! refusals say something of the one thing asked; a few say how the account itself stands with
//! Microsoft, and some of those look alike ([`Verdict::Denied`]), for whoever asked to tell apart.
//!
//! Only Graph's own words refuse anything ([`web`](crate::web)): an answer without them stops the
//! account for now, and undoes nothing.
//!
//! The codes, the one within saying more than the one it is in:
//! <https://learn.microsoft.com/en-us/graph/errors>. Exchange gives its own (`Error…`), which it has
//! from its older ways in:
//! <https://learn.microsoft.com/en-us/exchange/client-developer/web-service-reference/responsecode>.

use std::iter;

use ore_net::Response;
use serde_json::Value;

/// Codes Graph gives an account it keeps no mailbox of: a work account whose organization keeps
/// its mail elsewhere, or has no licence for it as things stand.
const NO_MAILBOX: [&str; 3] = ["MailboxNotEnabledForRESTAPI", "MailboxNotSupportedForRESTAPI", "MailboxNotFound"];
/// Codes Graph gives a delta round it no longer knows.
const EXPIRED: [&str; 3] = ["syncStateNotFound", "syncStateInvalid", "resyncRequired"];
/// The code Graph gives a mailbox with no room left, whatever the status.
const NO_ROOM: [&str; 1] = ["ErrorQuotaExceeded"];
/// The code Exchange gives a message deleted already, asked to delete it again.
const DELETED_ALREADY: [&str; 1] = ["ErrorCannotDeleteObject"];

/// What a mailbox with no room left is told as.
const FULL: &str = "This account’s mailbox is full.";
/// What an account Graph keeps no mailbox of is told as.
const NOT_THERE: &str = "Outlook has no mailbox for this account now, or its organization keeps its mail elsewhere.";

/// What Graph's answer to a request comes to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Verdict {
    /// It did as asked.
    Done,
    /// It keeps nothing there.
    Missing,
    /// It no longer knows the delta round the request went on with: it forgot it, or the folder's
    /// changes since outgrew it.
    Expired,
    /// It no longer lets the access token in. Nothing was done.
    TokenRefused,
    /// It asked for fewer requests for a while. Nothing was done.
    Throttled,
    /// Something else was at the message as it was asked, a change of someone else's say, in these
    /// words. Nothing was done, and in a moment it may be.
    InTheWay(String),
    /// It failed with this status, partway or before it began: whether it was done isn't said. It
    /// may do better soon.
    Failed(u16),
    /// It isn't allowed, in these words, whichever the code: the account, which its organization or
    /// Microsoft may have closed, its sign-in, or that one message. Nothing in the answer tells.
    Denied(String),
    /// It won't, for this reason.
    Refused(String),
    /// It serves nothing of the account as that stands, for this reason. Nothing was done.
    Unserved(String),
    /// What came, told so, isn't Graph's word on what was asked.
    Unread(String),
}

/// What Graph means by `response`, its answer to a request on its own, or to one of a batch.
pub(super) fn judge(response: &Response) -> Verdict {
    let status = response.status;
    let said = said(&response.body);
    let why = || {
        let message = said.as_ref().and_then(|said| said["message"].as_str()).map(str::trim);
        let message = message.filter(|message| !message.is_empty());
        message.map_or_else(|| format!("Outlook answered {status}."), str::to_owned)
    };
    match status {
        200..=299 => return Verdict::Done,
        401 => return Verdict::TokenRefused,
        429 | 509 => return Verdict::Throttled,
        // Too busy to have begun: it says when to come back.
        503 if response.retry_after.is_some() => return Verdict::Throttled,
        507 => return Verdict::Refused(FULL.to_owned()),
        410 => return Verdict::Expired,
        _ => {}
    }
    if let Some(verdict) = said.as_ref().and_then(|said| codes(said).find_map(meant_by)) {
        return verdict;
    }
    match status {
        404 if said.is_some() => Verdict::Missing,
        403 if said.is_some() => Verdict::Denied(why()),
        // Its own servers turn away what is too large without a word from Graph.
        413 => Verdict::Refused("The message is larger than Outlook takes.".to_owned()),
        409 | 412 | 423 => Verdict::InTheWay(why()),
        501 => Verdict::Refused("Outlook doesn’t do what Ore asked.".to_owned()),
        408 | 500.. => Verdict::Failed(status),
        _ if said.is_some() => Verdict::Refused(why()),
        _ => Verdict::Unread(format!("Outlook answered {status}, and didn’t say why.")),
    }
}

/// What `code` says, whatever the status it comes with: none for one that says no more than that.
fn meant_by(code: &str) -> Option<Verdict> {
    let is_of = |codes: &[&str]| codes.iter().any(|known| known.eq_ignore_ascii_case(code));
    if is_of(&NO_ROOM) {
        Some(Verdict::Refused(FULL.to_owned()))
    } else if is_of(&EXPIRED) {
        Some(Verdict::Expired)
    } else if is_of(&NO_MAILBOX) {
        Some(Verdict::Unserved(NOT_THERE.to_owned()))
    } else if is_of(&DELETED_ALREADY) {
        Some(Verdict::Missing)
    } else {
        None
    }
}

/// How Graph says why it turned a request down (OData's JSON error format), in `body`.
fn said(body: &[u8]) -> Option<Value> {
    let mut answer: Value = serde_json::from_slice(body).ok()?;
    answer.get_mut("error").map(Value::take).filter(Value::is_object)
}

/// The codes `said` gives, from the one that says most: each error may hold another, more exact one.
fn codes(said: &Value) -> impl Iterator<Item = &str> {
    let within = |error: &Value| ["innerError", "innererror"].into_iter().find(|name| error.get(name).is_some());
    let errors: Vec<&Value> = iter::successors(Some(said), |error| error.get(within(error)?)).collect();
    errors.into_iter().rev().filter_map(|error| error.get("code")?.as_str())
}

#[cfg(test)]
mod tests;
