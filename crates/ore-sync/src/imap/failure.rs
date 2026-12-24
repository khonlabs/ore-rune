//! What an IMAP server's failure comes to in the store's terms ([`ServerError`]): the one place
//! that tells a server that won't do what was asked, ever, from one that can't for now, that asks
//! Ore to slow down, or that turns down who signs in. A change refused for good is undone here, and
//! a password turned down is asked of the person again, so neither is said of a server that was
//! only busy.
//!
//! A server says which in the code before its words (RFC 5530), and the biggest give none, or one
//! that means something else: Gmail answers a sign-in past its limits `NO [ALERT] Too many
//! simultaneous connections.` or `NO System Error`, and lets go of a busy account with `BYE
//! [OVERQUOTA]`. Where the code doesn't tell, their words do.

use ore_core::ServerError;
use ore_imap::{Code, Error, State};

/// What servers say when they ask to be asked less: Gmail, Yahoo, Exchange Online.
const SLOW_DOWN: [&str; 3] = ["bandwidth limits", "rate limit", "throttled"];
/// What Exchange says to whatever is asked on a connection it signed in and has no mailbox behind.
const SERVES_NOTHING: &str = "authenticated but not connected";
/// What servers say when they can't serve Ore for now: Gmail, Dovecot, Yahoo, Exchange Online.
const FOR_NOW: [&str; 8] = [
    "simultaneous connections",
    "maximum number of connections",
    "system error",
    "server unavailable",
    "temporarily unavailable",
    "temporary failure",
    "try again later",
    SERVES_NOTHING,
];
/// What they say when they can't let anyone in for now, which of anything else asked could be said
/// for good.
const AT_THE_DOOR: [&str; 4] = ["too many", "temporar", "unavailable", "server busy"];

/// What the person hears of a server that looks for ASCII words alone, as Exchange does: Ore asks in
/// UTF-8 only for others.
const ASCII_ALONE: &str = "This server can only look for words in plain Latin letters.";

/// A kind of failure, to be given what to tell the person.
type Kind = fn(String) -> ServerError;

/// What the failure of anything asked of a server Ore is signed in to comes to. One that says no
/// without saying that it passes won't do it, ever.
pub(super) fn failure(error: Error) -> ServerError {
    let kind: Kind = match &error {
        Error::Refused(State { code: Some(Code::BadCharset), .. }) => |_| ServerError::Refused(ASCII_ALONE.to_owned()),
        Error::Closed(_) => ServerError::Unavailable,
        Error::LetGo(state) => turned_away(state).unwrap_or(ServerError::Unavailable),
        Error::Refused(state) | Error::Rejected(state) => reason(state).unwrap_or(ServerError::Refused),
        Error::Unsupported(_) | Error::MessageTooLarge { .. } => ServerError::Refused,
        Error::Garbled(_) | Error::TooLarge => ServerError::Garbled,
    };
    kind(error.to_string())
}

/// What a failure to sign in comes to. A server that says no without saying that it passes turned
/// the credentials down, whatever it calls that.
pub(super) fn sign_in_failure(error: Error) -> ServerError {
    match &error {
        Error::Refused(state) => turned_away(state).unwrap_or(ServerError::SignInRefused)(error.to_string()),
        _ => failure(error),
    }
}

/// Whether `error` leaves a connection that no more can be asked on: it broke, it said what Ore
/// can't follow, so where its next answer starts can't be told, or it says no to everything.
pub(super) fn is_the_end(error: &Error) -> bool {
    match error {
        Error::Closed(_) | Error::LetGo(_) | Error::Garbled(_) | Error::TooLarge => true,
        Error::Refused(state) | Error::Rejected(state) => says(state, &[SERVES_NOTHING]),
        Error::Unsupported(_) | Error::MessageTooLarge { .. } => false,
    }
}

/// Why `state` turns Ore away whole, letting it go or not letting it in, where it says. No server
/// does so for a full mailbox or for what was asked, so its quota or its limit is what it lets one
/// ask, and a bug of its own is one that keeps it from serving anyone.
fn turned_away(state: &State) -> Option<Kind> {
    match state.code {
        Some(Code::OverQuota | Code::Limit) => Some(ServerError::RateLimited),
        _ => reason(state).or_else(|| {
            let for_now = state.code == Some(Code::ServerBug) || says(state, &AT_THE_DOOR);
            for_now.then_some(ServerError::Unavailable)
        }),
    }
}

/// Why `state` says no, where its code or its words say: none when it only won't.
fn reason(state: &State) -> Option<Kind> {
    match state.code {
        Some(Code::SignInRefused) => Some(ServerError::SignInRefused),
        Some(Code::Unavailable) => Some(ServerError::Unavailable),
        Some(Code::Throttled) => Some(ServerError::RateLimited),
        _ if says(state, &SLOW_DOWN) => Some(ServerError::RateLimited),
        _ if says(state, &FOR_NOW) => Some(ServerError::Unavailable),
        _ => None,
    }
}

/// Whether any of `phrases`, in lower case, is among the words of `state`.
fn says(state: &State, phrases: &[&str]) -> bool {
    let words = state.text.to_ascii_lowercase();
    phrases.iter().any(|phrase| words.contains(phrase))
}

#[cfg(test)]
mod tests;
