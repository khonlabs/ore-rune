//! Names for files that come out of mail under one name another file has already.

/// The longest name a file system takes, as it counts ([`length`]).
pub(super) const LONGEST_NAME: usize = 255;

/// A longer "extension" is part of the name.
const LONGEST_EXTENSION: usize = 16;

/// The most characters Windows' own apps take in a file's whole path, as Windows counts them:
/// Excel opens none longer, though the system does up to 259.
#[cfg(windows)]
const LONGEST_PATH: usize = 218;

/// The `nth` name for a file named `name`: the name itself, then `name (2)` and on, its number
/// before its extension. One longer than `room` is cut short, never in its number, which makes it
/// another name, nor in its extension, which decides the app that opens it.
pub(super) fn numbered(name: &str, nth: usize, room: usize) -> String {
    let (stem, extension) = match name.rfind('.') {
        Some(dot) if dot > 0 && name.len() - dot - 1 <= LONGEST_EXTENSION => name.split_at(dot),
        _ => (name, ""),
    };
    let number = if nth > 1 { format!(" ({nth})") } else { String::new() };
    let room = room.saturating_sub(length(&number) + length(extension));
    let fits = |end: &usize| length(&stem[..*end]) <= room;
    let ends = stem.char_indices().map(|(at, _)| at).chain([stem.len()]);
    let end = ends.take_while(fits).last().unwrap_or_default();
    let stem = if end < stem.len() { stem[..end].trim_end() } else { stem };
    format!("{stem}{number}{extension}")
}

/// How long `name` is to this system's file systems: Windows counts UTF-16 units, the others bytes.
fn length(name: &str) -> usize {
    if cfg!(windows) { name.encode_utf16().count() } else { name.len() }
}

/// How long a name `folder` has room for, for the apps of this system to open the file by its
/// path.
#[cfg(windows)]
pub(super) fn room_in(folder: &std::path::Path) -> usize {
    use std::os::windows::ffi::OsStrExt as _;
    LONGEST_PATH.saturating_sub(folder.as_os_str().encode_wide().count() + 1).min(LONGEST_NAME)
}

/// How long a name `folder` has room for: any the file system takes.
#[cfg(not(windows))]
pub(super) fn room_in(_: &std::path::Path) -> usize {
    LONGEST_NAME
}

#[cfg(test)]
mod tests;
