//! The entry still being typed in an address field, to suggest people for, and the field once the
//! person chooses who they meant: an email's To, Cc and Bcc, and an event's guests, alike.

use super::{Address, is_envelope_path};

/// The fewest letters of an entry typed before people are suggested for it.
const SUGGESTED_FROM: usize = 2;

/// The entry still being typed at the end of address field `typed`, to suggest people for: what
/// follows the last comma, semicolon, `>` or address typed in full, once it is two letters or more.
pub fn typing_entry(typed: &str) -> Option<&str> {
    let typing = typed[typing_from(typed)..].trim();
    (typing.chars().count() >= SUGGESTED_FROM).then_some(typing)
}

/// Address field `typed` cut where the entries the person has finished end and the one still being
/// typed begins ([`typing_entry`]): those before a comma, a semicolon or a `>`, or typed in full
/// with a space after, as Gmail turns them into chips; and what follows.
pub fn finished_entries(typed: &str) -> (&str, &str) {
    let from = typed.rfind([',', ';', '>']).map_or(0, |at| at + 1);
    let mut finished = from;
    let mut at = from;
    for word in typed[from..].split_inclusive(char::is_whitespace) {
        at += word.len();
        // An address may yet grow while the caret is still on it: "a@x.co" becomes "a@x.com".
        if word.ends_with(char::is_whitespace) && is_complete_address(word.trim()) {
            finished = at;
        }
    }
    typed.split_at(finished)
}

/// Address field `typed` with the entry still being typed ([`typing_entry`]) replaced by `person`,
/// as a name and an address read back as one entry (`Ploy Srisuk <ploy@example.com>`), after the
/// entries typed before it.
pub fn choosing_entry(typed: &str, person: &Address) -> String {
    let before = typed[..typing_from(typed)].trim_end();
    match before {
        "" => person.to_string(),
        _ if before.ends_with([',', ';']) => format!("{before} {person}"),
        _ => format!("{before}, {person}"),
    }
}

/// Whether `email` is an address in full, as a person finishes typing one: a local part, one `@`
/// and a domain with a dot inside it, and nothing that would break the line it is written on.
pub fn is_complete_address(email: &str) -> bool {
    let readable = email.split_once('@').is_some_and(|(local, domain)| {
        !local.is_empty()
            && !domain.contains('@')
            && domain.contains('.')
            && !domain.starts_with('.')
            && !domain.ends_with('.')
    });
    readable && is_envelope_path(email)
}

/// Where the entry still being typed starts in `typed`: past the last comma, semicolon or `>`, and
/// past any address typed in full after it.
fn typing_from(typed: &str) -> usize {
    let from = typed.rfind([',', ';', '>']).map_or(0, |at| at + 1);
    let mut start = from;
    let mut at = from;
    for word in typed[from..].split_inclusive(char::is_whitespace) {
        at += word.len();
        if is_complete_address(word.trim()) {
            start = at;
        }
    }
    start
}

#[cfg(test)]
mod tests;
