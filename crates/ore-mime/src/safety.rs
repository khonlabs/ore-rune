//! Text that came from received mail (display names, message ids, file names, MIME types) ends up
//! in the headers Ore writes. None of it may carry a line break: one CR or LF ends a header line,
//! and two end the header block. The line-level rules ([`single_line`](ore_core::single_line),
//! [`addr_spec`](ore_core::addr_spec)) are the domain's, shared with what a person edits.

/// A msg-id without its brackets and the folds a long header line broke it with. `None` for one that
/// can't go as it is, empty, beyond ASCII, or so long that a folded References line would pass 998
/// octets: an id with letters left out is no message's, or another's.
pub(crate) fn message_id(id: &str) -> Option<String> {
    let left_out = |c: char| c.is_whitespace() || c.is_control() || c == '<' || c == '>';
    let id: String = id.chars().filter(|&c| !left_out(c)).collect();
    (id.is_ascii() && (1..=250).contains(&id.len())).then_some(id)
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
