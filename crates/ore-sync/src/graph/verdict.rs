//! What Graph's answer to a request comes to, by its status and the code it gives
//! ([`judge`]): done, nothing there, or why not and whether another try may do better. Most
//! refusals say something of the one thing asked; a few say how the account itself stands with
//! Microsoft, and some of those look alike ([`Verdict::Denied`]), for whoever asked to tell apart.
//!
//! Only Graph's own words refuse anything ([`web`](crate::web)): an answer without them stops the
//! account for now, and undoes nothing.
//!
//! The codes: <https://learn.microsoft.com/en-us/graph/errors>, and those Exchange gives of its own
//! (`Error…`), which no page of Microsoft's lists.

use ore_net::Response;
use serde::Deserialize;

/// Codes Graph gives a request it wasn't allowed: one the person who signed in, or their
/// organization, didn't allow Ore, or one for a message Exchange keeps where Ore can't reach it.
const DENIED: [&str; 3] = ["ErrorAccessDenied", "AccessDenied", "Authorization_RequestDenied"];
/// Codes Graph gives an account it keeps no mailbox of: a work account whose organization keeps
/// its mail elsewhere, or none.
const NO_MAILBOX: [&str; 3] = ["MailboxNotEnabledForRESTAPI", "MailboxNotSupportedForRESTAPI", "MailboxNotFound"];
/// Codes Graph gives a delta round it no longer knows.
const EXPIRED: [&str; 3] = ["syncStateNotFound", "syncStateInvalid", "resyncRequired"];
/// The code Graph gives a mailbox with no room left, whatever the status.
const NO_ROOM: [&str; 1] = ["ErrorQuotaExceeded"];
/// The code Exchange gives a message deleted already, asked to delete it again.
const DELETED_ALREADY: [&str; 1] = ["ErrorCannotDeleteObject"];

/// What a mailbox with no room left is told as.
const FULL: &str = "This account’s mailbox is full.";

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
    /// It isn't allowed, in these words: the account's sign-in, or that one message, which nothing in
    /// the answer tells.
    Denied(String),
    /// It won't, for this reason.
    Refused(String),
    /// What came, told so, isn't Graph's word on what was asked.
    Unread(String),
}

/// What Graph means by `response`, its answer to a request on its own, or to one of a batch.
pub(super) fn judge(response: &Response) -> Verdict {
    let status = response.status;
    let said = said(&response.body);
    let is_coded = |codes: &[&str]| {
        said.as_ref().is_some_and(|said| codes.iter().any(|code| code.eq_ignore_ascii_case(&said.code)))
    };
    let message = said.as_ref().map(|said| said.message.trim()).filter(|message| !message.is_empty());
    let why = || message.map_or_else(|| format!("Outlook answered {status}."), str::to_owned);
    let refused = |why: &str| Verdict::Refused(why.to_owned());
    match status {
        200..=299 => Verdict::Done,
        401 => Verdict::TokenRefused,
        429 | 509 => Verdict::Throttled,
        // Too busy to have begun: it says when to come back.
        503 if response.retry_after.is_some() => Verdict::Throttled,
        507 => refused(FULL),
        _ if is_coded(&NO_ROOM) => refused(FULL),
        410 => Verdict::Expired,
        _ if is_coded(&EXPIRED) => Verdict::Expired,
        _ if is_coded(&NO_MAILBOX) => {
            refused("This account has no Outlook mailbox Ore can reach: its organization keeps its mail elsewhere.")
        }
        _ if is_coded(&DELETED_ALREADY) => Verdict::Missing,
        404 if said.is_some() => Verdict::Missing,
        403 if is_coded(&DENIED) => Verdict::Denied(why()),
        // Its own servers turn away what is too large without a word from Graph.
        413 => refused("The message is larger than Outlook takes."),
        409 | 412 | 423 => Verdict::InTheWay(why()),
        501 => refused("Outlook doesn’t do what Ore asked."),
        408 | 500.. => Verdict::Failed(status),
        _ if said.is_some() => Verdict::Refused(why()),
        _ => Verdict::Unread(format!("Outlook answered {status}, and didn’t say why.")),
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

#[cfg(test)]
mod tests;
