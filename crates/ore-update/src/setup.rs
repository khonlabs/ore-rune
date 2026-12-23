//! Ore's installer for Windows, `setup.exe`: a small program of its own (`apps/setup`) carrying the
//! very zip a copy of Ore updates from, which it installs from as Rune's per-user installer does
//! (`rune-update`'s `win-install`, [`install`]). The release puts the two together with
//! [`put_together`], on whichever system it runs.
//!
//! What is installed is Ore alone: `ore.exe` then keeps itself current and takes itself out again,
//! and the installer is needed no more.

use rune_update::win_install::{ProductSpec, SetupMeta, append_overlay};

use crate::{APP, ARTIFACT, BUNDLE_ID, CHANNEL};

/// The program, at the top of the install folder and of each release's zip.
pub(crate) const EXE: &str = "ore.exe";

/// Inno Setup's entry for Ore among installed programs: its `AppId`, as Inno Setup keys it.
pub(crate) const INNO_ENTRY: &str = "{ACF9B1AC-526F-456D-927F-9DE3E259AC88}_is1";

/// Ore at `version` as Rune's installer knows it, whether it installs, updates or uninstalls it: its
/// entry among installed programs and its notifications' identity are both [`BUNDLE_ID`]; no URL
/// scheme of its own (`mailto:` is registered as Windows' Default apps expects, by Ore itself).
pub(crate) fn product(version: &str) -> ProductSpec {
    ProductSpec::new("Ore", BUNDLE_ID, EXE, version)
        .with_app_artifact(APP, ARTIFACT)
        .with_channels(CHANNEL, CHANNEL)
        .with_publisher("Khon Labs")
        .with_homepage("https://khonlabs.com/ore")
        .with_scheme("")
        .with_family("", vec![INNO_ENTRY.to_owned()])
}

/// `setup.exe` for the release at `version`: `launcher`, the installer as it was built, carrying
/// `zip`, what it installs. A signature goes on after this, since it covers what is carried too.
pub fn put_together(launcher: Vec<u8>, zip: &[u8], version: &str) -> Result<Vec<u8>, String> {
    let mut setup = launcher;
    append_overlay(&mut setup, zip, &SetupMeta::from_product(&product(version)))?;
    Ok(setup)
}

/// Installs the release this program carries, and exits once that is done. Returns when it carries
/// none, isn't asked to install (arguments the installer doesn't know) or doesn't run on Windows.
pub fn install(version: &str) {
    #[cfg(windows)]
    crate::windows::install(version);
    #[cfg(not(windows))]
    let _ = version;
}

#[cfg(test)]
mod tests;
