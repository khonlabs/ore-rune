//! Keeping a copy of Ore current from Khon Labs' release feed, as Ore's own updater rather than a
//! framework's: [`Feed`] reads the feed and says what it offers a copy at a [`Version`]; on a Mac, a
//! PC or Linux, [`Updater`] downloads that, checks it as far as the copy it replaces is trusted (a
//! Mac copy that is Khon Labs' signed app takes only Khon Labs' notarized app), and puts it in the
//! running copy's place ([`staging`]).
//!
//! Only a copy running from Ore's app, on Windows one Ore's installer put in a folder of the
//! person's own, or on Linux Ore's AppImage, replaces itself. One built and run by `cargo`, run from where it was downloaded or
//! kept in a folder the person can't change, learns of the newer Ore and points to its download
//! page instead.

#![forbid(unsafe_code)]

mod feed;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod mac;
pub mod staging;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
mod updater;
mod version;
#[cfg(target_os = "windows")]
mod windows;

pub use feed::{Download, Feed, Offer};
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
pub use updater::{Newer, Source, Updater};
pub use version::Version;

/// The kind of computer this copy is built for, as the feed names its downloads: `macos-arm64`,
/// `macos-x64`, `windows-x64`, `windows-arm64`, `linux-x64`, `linux-arm64`; none for one the feed has
/// no downloads for.
pub fn target() -> Option<&'static str> {
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        Some("macos-arm64")
    } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        Some("macos-x64")
    } else if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        Some("windows-x64")
    } else if cfg!(all(target_os = "windows", target_arch = "aarch64")) {
        Some("windows-arm64")
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some("linux-x64")
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        Some("linux-arm64")
    } else {
        None
    }
}
