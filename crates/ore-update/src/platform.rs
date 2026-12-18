//! Each system's copy of Ore, as Rune's updater replaces it, built on the updater's worker: the
//! signed feed, Rune's own web requests, and the copy this process runs from.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use rune_update::config::UpdaterConfig;
use rune_update::feed::{Feed, StaticJsonFeed};
use rune_update::platform::Platform;
use rune_update::service::MakePlatform;
use rune_update::store::UpdateStore;
use rune_update::transport::{Transport, UreqTransport};

use crate::{APP, ARTIFACT, CHANNEL, Copy, FEED, PUBLIC_KEYS};

/// The platform for the copy this process runs from, made on the updater's worker; none where it
/// can't keep itself current, and the updater says so.
pub(crate) fn for_this_copy(config: UpdaterConfig, store: Arc<dyn UpdateStore>) -> MakePlatform {
    Box::new(move || {
        let exe = std::env::current_exe().ok()?;
        #[cfg(windows)]
        crate::windows::settle(&exe, &config);
        if PUBLIC_KEYS.is_empty() {
            eprintln!("updater: off: no release signing key is built in (ore_update::PUBLIC_KEYS)");
            return None;
        }
        build(&exe, config, store)
    })
}

/// Khon Labs' manifest for Ore's stable channel; one naming another app, artifact or channel is
/// turned away.
fn feed() -> Arc<dyn Feed> {
    Arc::new(StaticJsonFeed::new(FEED).with_expected_identity(APP, ARTIFACT, CHANNEL))
}

/// Rune's own web requests, with the system's certificates.
fn transport() -> Arc<dyn Transport> {
    Arc::new(UreqTransport::new())
}

/// Ore.app, swapped whole for the newer one once it is downloaded and its signature, bundle
/// identifier and version check out.
#[cfg(target_os = "macos")]
fn build(exe: &Path, config: UpdaterConfig, store: Arc<dyn UpdateStore>) -> Option<Arc<dyn Platform>> {
    use rune_update::engine::UpdateEngine;
    use rune_update::hooks::DefaultHooks;
    use rune_update::macos::{MacPlatform, MacUpdateConfig};

    let engine = Arc::new(UpdateEngine::new(config.clone(), feed(), transport(), store));
    let mac = MacPlatform::with_engine(exe, config, MacUpdateConfig::default(), engine, Arc::new(DefaultHooks))?;
    Some(Arc::new(mac))
}

/// Ore's AppImage, replaced by the newer one beside it.
#[cfg(target_os = "linux")]
fn build(exe: &Path, config: UpdaterConfig, store: Arc<dyn UpdateStore>) -> Option<Arc<dyn Platform>> {
    use rune_update::engine::UpdateEngine;
    use rune_update::hooks::DefaultHooks;
    use rune_update::linux::{Linux, LinuxUpdateConfig};

    let linux = LinuxUpdateConfig::from_updater(&config);
    let engine = Arc::new(UpdateEngine::new(config, feed(), transport(), store));
    let copy = Linux::with_engine(exe, linux, engine, Arc::new(DefaultHooks))?;
    Some(Arc::new(copy))
}

/// The folder Ore's installer put it in.
#[cfg(windows)]
fn build(exe: &Path, config: UpdaterConfig, store: Arc<dyn UpdateStore>) -> Option<Arc<dyn Platform>> {
    crate::windows::platform(exe, config, feed(), transport(), store)
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
fn build(_: &Path, _: UpdaterConfig, _: Arc<dyn UpdateStore>) -> Option<Arc<dyn Platform>> {
    None
}

/// Hands this process to Rune's helper for `copy` when it was started as one.
pub(crate) fn run_if_asked(copy: &Copy, data: impl FnOnce() -> Option<PathBuf>) {
    use rune_update::apply::{ApplyHostConfig, run_if_asked_with};

    let host = ApplyHostConfig::new(data);
    #[cfg(target_os = "macos")]
    let host = host.with_macos(rune_update::macos::SupervisorOptions::default);
    #[cfg(target_os = "linux")]
    let host = {
        let config = copy.config();
        host.with_linux(move || rune_update::linux::LinuxUpdateConfig::from_updater(&config))
    };
    #[cfg(windows)]
    let host = crate::windows::host(copy, host);
    #[cfg(not(any(target_os = "linux", windows)))]
    let _ = copy;
    run_if_asked_with(host);
}
