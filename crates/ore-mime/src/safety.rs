//! Text that came from received mail (display names, message ids, file names, MIME types) ends up
//! in the headers Ore writes. None of it may carry a line break: one CR or LF ends a header line,
//! and two end the header block. The line-level rules ([`single_line`](ore_core::single_line),
//! [`addr_spec`](ore_core::addr_spec)) are the domain's, shared with what a person edits.

/// Longest msg-id a header line holds behind the longest name of a field that has one, `In-Reply-To: <…>`
/// (RFC 5322 §2.1.1).
const MAX_MESSAGE_ID: usize = 998 - "In-Reply-To: <>".len();

/// `id`, a msg-id without its brackets, where a header can hold it: as it was written, however odd, spaces
/// in it too, since what it names is found by it letter for letter. `None` for one that would break the
/// line or its brackets, that no line holds, or that is beyond ASCII, which many servers would refuse the
/// whole message for.
pub(crate) fn message_id(id: &str) -> Option<&str> {
    let holds = |byte: u8| (b' '..=b'~').contains(&byte) && byte != b'<' && byte != b'>';
    (!id.trim().is_empty() && id.len() <= MAX_MESSAGE_ID && id.bytes().all(holds)).then_some(id)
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
