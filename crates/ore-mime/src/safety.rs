//! Text that came from received mail (display names, message ids, file names, MIME types) ends up
//! in the headers Ore writes. None of it may carry a line break: one CR or LF ends a header line,
//! and two end the header block. The line-level rules ([`single_line`](ore_core::single_line),
//! [`addr_spec`](ore_core::addr_spec)) are the domain's, shared with what a person edits.

/// A msg-id without its brackets: visible ASCII only, and short enough that a folded References
/// line stays under 998 octets. `None` when nothing usable is left.
pub(crate) fn message_id(id: &str) -> Option<String> {
    let cleaned: String = id.chars().filter(|&c| c.is_ascii_graphic() && c != '<' && c != '>').collect();
    (!cleaned.is_empty() && cleaned.len() <= 250).then_some(cleaned)
}

/// `type/subtype` made of RFC 2045 token characters, in lowercase; anything else goes out as
/// `application/octet-stream`.
pub(crate) fn mime_type(value: &str) -> String {
    const TSPECIALS: &str = "()<>@,;:\\\"/[]?=";
    let value = value.trim().to_ascii_lowercase();
    let is_token = |part: &str| {
        !part.is_empty() && part.len() <= 127 && part.chars().all(|c| c.is_ascii_graphic() && !TSPECIALS.contains(c))
    };
    match value.split_once('/') {
        Some((kind, subtype)) if is_token(kind) && is_token(subtype) => value,
        _ => "application/octet-stream".to_owned(),
    }
}

#[cfg(test)]
mod tests;
