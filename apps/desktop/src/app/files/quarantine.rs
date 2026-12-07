//! The system's mark on a file that came from elsewhere, here from mail, so the system checks
//! what opening it does: macOS's Gatekeeper asks before an app or script from it runs, and
//! Windows' Attachment Manager and SmartScreen treat it as from the internet. Linux has no such
//! mark.
//!
//! A file Ore can't mark stays as it is, and opens as any other file would: a disk that keeps no
//! marks (FAT, many network shares) can still hold it.

use std::path::Path;

/// Marks the file at `path` as one that came from mail, unless the system has marked it already.
#[cfg(target_os = "macos")]
pub(crate) fn mark(path: &Path) {
    /// The extended attribute Gatekeeper reads.
    const QUARANTINE: &str = "com.apple.quarantine";
    // A sandboxed build's files are marked as they are made, and keep that mark.
    if matches!(xattr::get(path, QUARANTINE), Ok(Some(_))) {
        return;
    }
    // "flags;time;agent;event": the flags macOS's own API writes on what a program that isn't
    // sandboxed downloads (0081, as a browser's downloads carry), the time in hex seconds, and Ore
    // as the agent, with no entry in the system's log of downloads.
    let seconds = ore_ui::format::now().as_second();
    let value = format!("0081;{seconds:08x};Ore;");
    xattr::set(path, QUARANTINE, value.as_bytes()).ok();
}

/// Marks the file at `path` as one that came from the internet: the Mark of the Web, an
/// alternate data stream NTFS keeps beside it.
#[cfg(windows)]
pub(crate) fn mark(path: &Path) {
    let mut stream = path.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    // Zone 3 is the internet.
    std::fs::write(stream, "[ZoneTransfer]\r\nZoneId=3\r\n").ok();
}

/// Linux and the other Unix desktops have no mark for a file from elsewhere.
#[cfg(not(any(target_os = "macos", windows)))]
pub(crate) fn mark(_: &Path) {}
