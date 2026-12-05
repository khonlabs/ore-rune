//! Text that came from received mail (display names, message ids, file names, MIME types) ends up
//! in the headers Ore writes. None of it may carry a line break: one CR or LF ends a header line,
//! and two end the header block.

/// `text` on one line: every C0/C1 control, DEL and Unicode line or paragraph separator becomes a
/// space.
pub fn single_line(text: &str) -> String {
    text.chars().map(|c| if breaks_line(c) { ' ' } else { c }).collect()
}

/// Whether `c` could end a header line or a command: a control character (CR, LF, NUL, NEL…), DEL,
/// or a Unicode line or paragraph separator.
pub(crate) fn breaks_line(c: char) -> bool {
    c.is_control() || matches!(c, '\u{2028}' | '\u{2029}')
}

/// An addr-spec safe between angle brackets and after `MAIL FROM:` / `RCPT TO:`. Only what breaks
/// the line or the brackets is removed; anything else odd is left for the server to refuse visibly.
pub(crate) fn addr_spec(address: &str) -> String {
    let kept: String = address.chars().filter(|&c| !breaks_line(c) && c != '<' && c != '>').collect();
    kept.trim().to_owned()
}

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
