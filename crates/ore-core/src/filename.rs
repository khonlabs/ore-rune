//! Attachment names come from the sender: they may hold line breaks, path separators, invisible
//! characters or bidirectional controls that make `Invoice[U+202E]fdp.command` read as
//! `Invoicednammoc.pdf`, and be of any length. Every name Ore shows is cleaned here first
//! ([`sanitized`]), and made one its file system takes where it is written ([`on_disk`]), apart from
//! those there already ([`numbered`], [`free`]).
//!
//! A name too long loses its middle, never its end: what tells two files apart, a version, a date or
//! a number, stands there, and its extension decides the app that opens it.

use std::path::Path;

use unicode_segmentation::UnicodeSegmentation as _;

use crate::Platform;

/// Longest name a file system takes, in what it counts: bytes on macOS and Linux (`NAME_MAX`), UTF-16
/// units on Windows. It is as many characters as any of them holds, so the longest one to show too.
pub const MAX_LEN: usize = 255;
/// Longest name [`escaped`] returns before it gives up with "…", in characters.
pub const MAX_ESCAPED_CHARS: usize = 240;
/// Most scalars [`escaped`] reads. One character can hold any number of combining marks, so the
/// character limit alone bounds neither the work nor the result. Eight per character leaves room
/// for Thai and Indic names, which take up to four, and for `[U+XXXX]` escapes.
pub const MAX_ESCAPED_SCALARS: usize = 8 * MAX_ESCAPED_CHARS;
/// A longer "extension", in bytes, is part of the name.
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

/// The name of the file at `path` on this computer: its own, or the whole path where it ends in none.
pub fn of_path(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |name| name.to_string_lossy().into_owned())
}

/// The name a file is shown under, or `None` when nothing is left of `raw`: its own, should `raw` be
/// a whole path, [`cleaned`], and at most as long as a file system could take.
pub fn sanitized(raw: &str) -> Option<String> {
    let name = cleaned(own_name(raw))?;
    let (stem, extension) = split(&name);
    Some(joined(stem, extension, MAX_LEN, |text| text.chars().count()))
}

/// Removes control characters, line and paragraph separators, bidirectional controls and other
/// invisible scalars ([`is_hidden`]); replaces `/`, `\` and `:` with `-`; and trims dots and spaces
/// from both ends. ZWJ and ZWNJ stay: emoji and Persian or Indic names need them. `None` when
/// nothing is left.
fn cleaned(raw: &str) -> Option<String> {
    let mut cleaned = String::with_capacity(raw.len());
    for c in raw.chars().filter(|c| !is_hidden(*c)) {
        match c {
            '/' | '\\' | ':' => cleaned.push('-'),
            // One space of a run: a longer one pushes the extension out of sight.
            _ if c.is_whitespace() && cleaned.ends_with(char::is_whitespace) => {}
            _ => cleaned.push(c),
        }
    }
    let name = cleaned.trim_matches(|c: char| c == '.' || c.is_whitespace());
    (!name.is_empty()).then(|| name.to_owned())
}

/// The file's own name, when `raw` is where it was on its sender's Windows (`C:\scans\a.pdf`,
/// `\\server\scans\a.pdf`).
fn own_name(raw: &str) -> &str {
    let is_path =
        raw.starts_with("\\\\") || matches!(raw.as_bytes(), [drive, b':', b'\\', ..] if drive.is_ascii_alphabetic());
    if is_path { raw.rsplit('\\').next().unwrap_or(raw) } else { raw }
}

/// The name a file shown as `name` is written to disk under on `platform`: `name` cleaned (it
/// should be already), or "attachment" when nothing is left of it, as [`written`] there.
pub fn on_disk(name: &str, platform: Platform) -> String {
    let name = cleaned(name).unwrap_or_else(|| NAMELESS.to_owned());
    let (stem, extension) = split(&name);
    written(stem, extension, platform)
}

/// The name of a new file on `platform` which `is_taken` says no other has: `stem` cleaned and
/// `extension`, or the first after it that is free ([`numbered`]).
pub fn free(stem: &str, extension: &str, platform: Platform, is_taken: impl Fn(&str) -> bool) -> String {
    let stem = cleaned(stem).unwrap_or_else(|| NAMELESS.to_owned());
    let name = written(&stem, &format!(".{extension}"), platform);
    let mut free = name.clone();
    let mut nth = 1;
    while is_taken(&free) {
        nth += 1;
        free = numbered(&name, nth, MAX_LEN, platform);
    }
    free
}

/// The `nth` name for a file written as `name` on `platform`: the name itself, then `name (2)` and
/// on. One longer than `room` is cut in the middle as any other is, never in its number, so each is
/// another name and one is free.
pub fn numbered(name: &str, nth: usize, room: usize, platform: Platform) -> String {
    let (stem, extension) = split(name);
    let number = if nth > 1 { format!(" ({nth})") } else { String::new() };
    joined(stem, &format!("{number}{extension}"), room, length_on(platform))
}

/// `stem` and `suffix`, both cleaned, as one name the file systems of `platform` take. On Windows,
/// the characters they refuse become `-`, and a name kept for a device (`CON`, `nul.txt`) gets `_`
/// in front.
fn written(stem: &str, suffix: &str, platform: Platform) -> String {
    if platform != Platform::Windows {
        return joined(stem, suffix, MAX_LEN, length_on(platform));
    }
    let before_dot = stem.split('.').next().unwrap_or_default().trim_end();
    let is_device = WINDOWS_DEVICES.iter().any(|device| before_dot.eq_ignore_ascii_case(device));
    let stem = format!("{}{stem}", if is_device { "_" } else { "" });
    joined(&stem, suffix, MAX_LEN, length_on(platform)).replace(WINDOWS_REFUSES, "-")
}

/// How the file systems of `platform` count how long a name is.
fn length_on(platform: Platform) -> fn(&str) -> usize {
    match platform {
        Platform::Windows => |name| name.encode_utf16().count(),
        Platform::Mac | Platform::Linux => str::len,
    }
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

/// `name` before its extension, and the extension with its dot, if it has one.
fn split(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(dot) if dot > 0 && name.len() - dot - 1 <= MAX_EXTENSION_LEN => name.split_at(dot),
        _ => (name, ""),
    }
}

/// `stem` then `suffix`, "…" for the middle of a stem that would make them longer than `room` as
/// `length` counts. It is cut between characters, never inside one.
fn joined(stem: &str, suffix: &str, room: usize, length: fn(&str) -> usize) -> String {
    let room = room.saturating_sub(length(suffix));
    if length(stem) <= room {
        return format!("{stem}{suffix}");
    }
    let room = room.saturating_sub(length("…"));
    let (end, used) = fitting(stem.graphemes(true).rev(), room / 2, length);
    let (start, _) = fitting(stem.graphemes(true), room - used, length);
    format!("{}…{}{suffix}", stem[..start].trim_end(), stem[stem.len() - end..].trim_start())
}

/// How many bytes the first of `characters` that fit in `room` are, and how long they are as
/// `length` counts.
fn fitting<'a>(characters: impl Iterator<Item = &'a str>, room: usize, length: fn(&str) -> usize) -> (usize, usize) {
    let (mut bytes, mut used) = (0, 0);
    for character in characters {
        let more = used + length(character);
        if more > room {
            break;
        }
        (bytes, used) = (bytes + character.len(), more);
    }
    (bytes, used)
}

#[cfg(test)]
mod tests;
