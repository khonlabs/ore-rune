//! Khon Labs' release feed: one JSON file naming the latest Ore, the page people download it from
//! by hand, and, for each kind of computer it is built for, the archive a copy of Ore replaces
//! itself with.
//!
//! ```json
//! {
//!   "version": "0.2.0",
//!   "page": "https://updates.khonlabs.com/ore/releases/Ore-0.2.0.html",
//!   "notes": "https://updates.khonlabs.com/ore/releases/Ore-0.2.0.html",
//!   "downloads": {
//!     "macos-arm64": {
//!       "url": "https://updates.khonlabs.com/ore/releases/Ore-0.2.0-macos-arm64.zip",
//!       "size": 9448938,
//!       "sha256": "…64 hex digits…"
//!     },
//!     "windows-x64": {
//!       "url": "https://updates.khonlabs.com/ore/releases/Ore-0.2.0-windows-x64.zip",
//!       "size": 8123456,
//!       "sha256": "…64 hex digits…"
//!     }
//!   }
//! }
//! ```
//!
//! The feed is trusted only as far as HTTPS takes it: its size and SHA-256 are what the feed says,
//! so a download cut short or changed on the way is turned away before it is unpacked. Beyond
//! that, a Mac copy that is Khon Labs' signed app puts in place only Khon Labs' notarized app
//! (`crate::mac`); while Ore is released unsigned, on Macs and on Windows, the feed is all.

use std::collections::BTreeMap;

use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::Version;

/// The feed, as read: every address in it `https:`, every digest one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Feed {
    pub version: Version,
    /// Where the latest Ore is downloaded by hand.
    pub page: String,
    /// What changed in it, when the feed says.
    pub notes: Option<String>,
    /// The archive of the latest Ore for each kind of computer, by [`target`](crate::target).
    pub downloads: BTreeMap<String, Download>,
}

/// An archive of the latest Ore: a zip holding its app (on Windows, its `ore.exe`).
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Download {
    pub url: String,
    /// Its length in bytes.
    pub size: u64,
    /// Its SHA-256, in lowercase hex.
    pub sha256: String,
}

/// The feed as it is written, before it is checked.
#[derive(Deserialize)]
struct Written {
    version: String,
    page: String,
    #[serde(default)]
    notes: Option<String>,
    #[serde(default)]
    downloads: BTreeMap<String, Download>,
}

impl Feed {
    /// The feed `bytes` hold; why not, when they hold no feed Ore can trust.
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        let written: Written =
            serde_json::from_slice(bytes).map_err(|err| format!("the release feed is garbled: {err}"))?;
        let version = Version::parse(&written.version)
            .ok_or_else(|| format!("the release feed names no version Ore reads: “{}”", written.version))?;
        secure(&written.page)?;
        if let Some(notes) = &written.notes {
            secure(notes)?;
        }
        for (target, download) in &written.downloads {
            secure(&download.url)?;
            let digest = &download.sha256;
            if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) {
                return Err(format!("the release feed’s digest for {target} isn’t a SHA-256 in lowercase hex"));
            }
        }
        Ok(Self { version, page: written.page, notes: written.notes, downloads: written.downloads })
    }
}

/// What the feed offers a copy of Ore older than the latest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub version: Version,
    /// Where it is downloaded by hand.
    pub page: String,
    /// The archive this copy replaces itself with; none where the feed has none for its kind of
    /// computer, and the page is the way to it.
    pub download: Option<Download>,
}

impl Feed {
    /// What the feed offers a copy of Ore at `this` version, built for `target`: none when it is
    /// the latest already, or newer than the feed's.
    pub fn offer(mut self, this: Version, target: Option<&str>) -> Option<Offer> {
        if self.version <= this {
            return None;
        }
        let download = target.and_then(|target| self.downloads.remove(target));
        Some(Offer { version: self.version, page: self.page, download })
    }
}

impl Download {
    /// Why `bytes` aren't this archive: a length or a SHA-256 other than the feed's.
    pub fn check(&self, bytes: &[u8]) -> Result<(), String> {
        if bytes.len() as u64 != self.size {
            return Err(format!("the update came with {} bytes, not the {} the feed lists", bytes.len(), self.size));
        }
        if hex(&Sha256::digest(bytes)) != self.sha256 {
            return Err("the update isn’t the file the feed lists: its SHA-256 differs".to_owned());
        }
        Ok(())
    }
}

/// Turns away an address anyone along the way could read or change.
fn secure(url: &str) -> Result<(), String> {
    if url.starts_with("https://") {
        Ok(())
    } else {
        Err(format!("the release feed points to an address that isn’t secure: {url}"))
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests;
