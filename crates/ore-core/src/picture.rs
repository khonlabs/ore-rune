//! What kind of picture some bytes are, by the bytes themselves: a name or a type that came with them says
//! what someone thought they were, or wants them taken for.

/// The brands a photograph in HEIC is written under, an iPhone's among them (ISO/IEC 23008-12 §B.4).
const HEIC: [&[u8]; 4] = [b"heic", b"heix", b"mif1", b"msf1"];

/// The kinds of picture every mail program shows among a message's words.
const SHOWN_IN_MAIL: [&str; 4] = ["image/png", "image/jpeg", "image/gif", "image/webp"];

/// Whether a picture of `mime_type` shows among a message's words in every mail program: another kind, a
/// photograph in HEIC say, is sent as a file.
pub fn shows_in_mail(mime_type: &str) -> bool {
    SHOWN_IN_MAIL.iter().any(|kind| mime_type.eq_ignore_ascii_case(kind))
}

/// The type of the picture `bytes` are, by how they start: `None` for any other bytes.
pub fn picture_type(bytes: &[u8]) -> Option<&'static str> {
    let starts = |prefix: &[u8]| bytes.starts_with(prefix);
    let at = |from: usize, what: &[u8]| bytes.get(from..from + what.len()) == Some(what);
    if starts(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if starts(b"\xff\xd8\xff") {
        Some("image/jpeg")
    } else if starts(b"GIF87a") || starts(b"GIF89a") {
        Some("image/gif")
    } else if starts(b"RIFF") && at(8, b"WEBP") {
        Some("image/webp")
    } else if at(4, b"ftyp") && (at(8, b"avif") || at(8, b"avis")) {
        Some("image/avif")
    } else if at(4, b"ftyp") && HEIC.iter().any(|brand| at(8, brand)) {
        Some("image/heic")
    } else if starts(b"BM") {
        Some("image/bmp")
    } else if starts(b"\0\0\x01\0") {
        Some("image/x-icon")
    } else if is_svg(bytes) {
        Some("image/svg+xml")
    } else {
        None
    }
}

/// Whether `bytes` are an SVG drawing: XML whose first element, in its first kilobyte, is `<svg>`.
fn is_svg(bytes: &[u8]) -> bool {
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(1024)]);
    let mut rest = head.trim_start_matches('\u{feff}').trim_start();
    // The XML declaration, comments and the drawing's doctype may come before it.
    while let Some(skipped) = prologue(rest) {
        let Some(skipped) = skipped else { return false };
        rest = rest[skipped..].trim_start();
    }
    rest.strip_prefix("<svg")
        .is_some_and(|after| after.starts_with(|c: char| c.is_ascii_whitespace() || c == '>' || c == '/'))
}

/// How long the piece of an SVG drawing's prologue `text` starts with is: `None` when it starts
/// with none, `Some(None)` when that piece doesn't end in it.
fn prologue(text: &str) -> Option<Option<usize>> {
    let pieces = [("<?", "?>"), ("<!--", "-->"), ("<!DOCTYPE svg", ">")];
    let (start, end) = pieces.into_iter().find(|(start, _)| text.starts_with(start))?;
    Some(text[start.len()..].find(end).map(|at| start.len() + at + end.len()))
}

#[cfg(test)]
mod tests;
