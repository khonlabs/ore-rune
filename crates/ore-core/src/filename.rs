//! Attachment names come from the sender: they may hold line breaks, path separators, invisible
//! characters or bidirectional controls that make `Invoice[U+202E]fdp.command` read as
//! `Invoicednammoc.pdf`, and be of any length. Every name Ore shows or writes to disk is cleaned
//! here first.

use unicode_segmentation::UnicodeSegmentation as _;

use crate::Platform;

/// Longest cleaned name, in UTF-8 bytes: room for an id and a dash in front within the 255 bytes a
/// path component holds.
pub const MAX_LEN: usize = 180;
/// Longest name [`escaped`] returns before it gives up with "…", in characters.
pub const MAX_ESCAPED_CHARS: usize = 240;
/// Most scalars [`escaped`] reads. One character can hold any number of combining marks, so the
/// character limit alone bounds neither the work nor the result. Eight per character leaves room
/// for Thai and Indic names, which take up to four, and for `[U+XXXX]` escapes.
pub const MAX_ESCAPED_SCALARS: usize = 8 * MAX_ESCAPED_CHARS;
/// When a name is shortened, a longer "extension" counts as part of the name.
const MAX_EXTENSION_LEN: usize = 16;
/// The name of a file that has none left once cleaned.
const NAMELESS: &str = "attachment";
/// Characters Windows' file systems refuse in a name, besides the separators [`sanitized`]
/// replaces and the controls it removes.
const WINDOWS_REFUSES: [char; 6] = ['<', '>', '"', '|', '?', '*'];
/// Names Windows keeps for devices, whatever extension follows them: `NUL.txt` is `NUL`.
const WINDOWS_DEVICES: [&str; 30] = [
    "CON", "PRN", "AUX", "NUL", "COM0", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "COM¹",
    "COM²", "COM³", "LPT0", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9", "LPT¹", "LPT²",
    "LPT³",
];

/// The name to show and to save under, or `None` when nothing is left of it.
///
/// Removes control characters, line and paragraph separators, bidirectional controls and other
/// invisible scalars ([`is_hidden`]); replaces `/`, `\` and `:` with `-`; trims dots and spaces from
/// both ends; and shortens a name over [`MAX_LEN`] bytes, keeping its extension, which decides the
/// app that opens it. ZWJ and ZWNJ stay: emoji and Persian or Indic names need them.
pub fn sanitized(raw: &str) -> Option<String> {
    let mut cleaned = String::with_capacity(raw.len());
    for c in own_name(raw).chars().filter(|c| !is_hidden(*c)) {
        match c {
            '/' | '\\' | ':' => cleaned.push('-'),
            // One space of a run: a longer one pushes the extension out of sight.
            _ if c.is_whitespace() && cleaned.ends_with(char::is_whitespace) => {}
            _ => cleaned.push(c),
        }
    }
    let name = trimmed(&cleaned);
    match name.len() {
        0 => None,
        len if len > MAX_LEN => Some(shortened(name)),
        _ => Some(name.to_owned()),
    }
}

/// The file's own name, when `raw` is where it was on its sender's Windows (`C:\scans\a.pdf`, `\\server\scans\a.pdf`).
fn own_name(raw: &str) -> &str {
    let is_path =
        raw.starts_with("\\\\") || matches!(raw.as_bytes(), [drive, b':', b'\\', ..] if drive.is_ascii_alphabetic());
    if is_path { raw.rsplit('\\').next().unwrap_or(raw) } else { raw }
}

/// The name a file shown as `name` is written to disk under on `platform`: `name` cleaned (it
/// should be already), or "attachment" when nothing is left of it. On Windows, the characters its
/// file systems refuse become `-`, and a name it keeps for a device (`CON`, `nul.txt`) gets `_` in
/// front.
pub fn on_disk(name: &str, platform: Platform) -> String {
    let name = sanitized(name).unwrap_or_else(|| NAMELESS.to_owned());
    if platform != Platform::Windows {
        return name;
    }
    let name: String = name.chars().map(|c| if WINDOWS_REFUSES.contains(&c) { '-' } else { c }).collect();
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    if WINDOWS_DEVICES.iter().any(|device| stem.eq_ignore_ascii_case(device)) { format!("_{name}") } else { name }
}

/// The name as the sender wrote it, with every scalar [`sanitized`] removes spelled out
/// (`[U+202E]`), so the reader can show it without it reordering or breaking the text around it.
/// Long names end in "…".
pub fn escaped(raw: &str) -> String {
    let mut escaped = String::new();
    let mut scalars = 0;
    let mut truncated = false;
    for c in raw.chars() {
        if scalars >= MAX_ESCAPED_SCALARS {
            truncated = true;
            break;
        }
        if is_hidden(c) {
            let escape = format!("[U+{:04X}]", u32::from(c));
            scalars += escape.len();
            escaped.push_str(&escape);
        } else {
            escaped.push(c);
            scalars += 1;
        }
    }
    let mut characters = escaped.grapheme_indices(true);
    match characters.nth(MAX_ESCAPED_CHARS) {
        Some((cut, _)) => escaped.truncate(cut),
        None if !truncated => return escaped,
        None => {}
    }
    escaped.push('…');
    escaped
}

/// What a file shown as `name` was sent as, when its sender wrote `raw`: `raw` [`escaped`], or
/// `None` when cleaning changed nothing.
pub fn sent_as(raw: &str, name: &str) -> Option<String> {
    (raw != name).then(|| escaped(raw))
}

/// Invisible scalars that carry nothing a file name needs, or that make it read as something else.
pub fn is_hidden(c: char) -> bool {
    matches!(
        u32::from(c),
        0x00..=0x1F | 0x7F..=0x9F // C0 and C1 controls, DEL
            | 0x061C | 0x200E | 0x200F | 0x202A..=0x202E | 0x2066..=0x2069 // bidirectional marks and controls
            | 0x200B | 0x2060..=0x2064 | 0xFEFF // zero-width space, word joiner, invisible operators, BOM
            | 0x2028 | 0x2029 // line and paragraph separators
            | 0x00AD | 0x034F | 0x180E | 0x206A..=0x206F | 0xFFF9..=0xFFFB // drawn as nothing
            | 0x115F | 0x1160 | 0x2800 | 0x3164 | 0xFFA0 // drawn as blank: Hangul fillers, the empty Braille cell
    )
}

fn trimmed(name: &str) -> &str {
    name.trim_matches(|c: char| c == '.' || c.is_whitespace())
}

/// Cuts the stem at a character boundary so that it and its extension fit [`MAX_LEN`].
fn shortened(name: &str) -> String {
    let (stem, suffix) = match name.rfind('.') {
        Some(dot) if dot > 0 && name.len() - dot - 1 <= MAX_EXTENSION_LEN => name.split_at(dot),
        _ => (name, ""),
    };
    let mut used = suffix.len();
    let mut kept = String::new();
    for character in stem.graphemes(true) {
        if used + character.len() > MAX_LEN {
            break;
        }
        kept.push_str(character);
        used += character.len();
    }
    let head = trimmed(&kept);
    format!("{}{suffix}", if head.is_empty() { NAMELESS } else { head })
}

#[cfg(test)]
mod tests;
