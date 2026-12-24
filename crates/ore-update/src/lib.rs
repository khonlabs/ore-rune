//! Keeping a copy of Ore current, through Rune's own updater (`rune-update`), as opencode keeps
//! itself current: this crate is Ore's configuration of it, and nothing more.
//!
//! - **The feed:** Khon Labs' `schema: 1` manifest for Ore's stable channel ([`FEED`]), whose every
//!   download is signed with Khon Labs' Ed25519 key ([`PUBLIC_KEYS`]); a manifest that isn't, or
//!   whose release sequence goes back, is turned away. scripts/release/publish.sh writes and signs
//!   it.
//! - **Each system's copy** ([`platform`]): Ore.app on a Mac, swapped whole for the newer one Rune
//!   downloads and checks; on Windows the folder Ore's own installer put it in ([`setup`],
//!   [`windows`]); on Linux Ore's AppImage. Anywhere else, or a copy built from source,
//!   doesn't keep itself current: the updater says so ([`View::Disabled`]).
//! - **The work** runs on the updater's worker; the window drives [`UpdaterService`] from its poll
//!   and draws its [`Snapshot`].
//! - **What Ore does when started for it**: a newer Ore says which it is before the updater puts it in
//!   place (`--version`), putting it there happens in a copy of Ore started for it after Ore quits
//!   (`--apply-update`), and on Windows uninstalling is Ore's too (`--uninstall`): [`run_if_asked`]
//!   takes them, first thing in `main`.

#![forbid(unsafe_code)]

mod platform;
pub mod setup;
#[cfg(windows)]
mod windows;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use rune_update::config::UpdaterConfig;
use rune_update::model::BuildChannel;
use rune_update::service::MakePlatform;
use rune_update::store::{FileUpdateStore, UpdateStore};
use rune_update::trust::{SignatureMode, TrustPolicy};

pub use rune_update::machine::{Target, View};
pub use rune_update::platform::{Platform, Report, StageStep};
pub use rune_update::service::{Answer, Progress, QuitDecision, QuitRequester, Snapshot, Ticket, UpdaterService};

/// Ore's id among a system's apps: a Mac's bundle identifier, which a newer Ore.app must carry too, and
/// on Windows its entry among installed programs. Never change it: another id is another app, which a
/// PC would install beside the Ore it has.
pub const BUNDLE_ID: &str = "com.khonlabs.ore";

/// Ore's name in the feed: the manifest names the app, the artifact and the channel it is for, and
/// a copy takes only its own.
pub const APP: &str = "ore";
/// The desktop app, as against anything else Khon Labs ships under Ore's name.
pub const ARTIFACT: &str = "desktop";
/// The channel every copy of Ore follows.
pub const CHANNEL: &str = "stable";

/// The manifest every copy of Ore reads.
pub const FEED: &str = "https://updates.khonlabs.com/ore/stable/latest.json";

/// Khon Labs' release signing keys (Ed25519 public keys), as `rune-update-sign keygen` prints
/// them: every download the feed names must be signed by one. Its secret half is the release
/// workflow's `ORE_UPDATE_SIGNING_KEY`, kept offline too. A new key goes in beside the old one, and
/// the old one leaves only once no copy that trusts it alone is still about: a copy takes a feed
/// signed by a key it holds, and no other.
pub const PUBLIC_KEYS: &[[u8; 32]] = &[
    // 2026-12-19, base64 MrQm/Afk9GMUYH6HWIbYPop6rXiFAkH1Za7hiTQaw34=
    [
        0x32, 0xb4, 0x26, 0xfc, 0x07, 0xe4, 0xf4, 0x63, 0x14, 0x60, 0x7e, 0x87, 0x58, 0x86, 0xd8, 0x3e, 0x8a, 0x7a,
        0xad, 0x78, 0x85, 0x02, 0x41, 0xf5, 0x65, 0xae, 0xe1, 0x89, 0x34, 0x1a, 0xc3, 0x7e,
    ],
];

/// Wakes the window from the updater's worker: Rune's own waker type.
pub type Waker = Arc<dyn Fn() + Send + Sync>;

/// How long after Ore opens it first looks: never in the way of the first frames.
const FIRST_LOOK: Duration = Duration::from_secs(10);

/// How long Ore waits between looks after that: a release reaches a copy left open within the hour.
const INTERVAL: Duration = Duration::from_secs(60 * 60);

/// This copy of Ore, as the updater needs to know it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Copy {
    /// This copy's version.
    pub version: String,
    /// Where the updater downloads into and keeps what it knows, outside wherever Ore is installed.
    pub updates: PathBuf,
}

impl Copy {
    /// What this copy says of itself on `--version`, word for word as the updater that downloaded it
    /// expects it: `ore 0.33.0 (stable)`.
    pub fn banner(&self) -> String {
        format!("{APP} {} ({CHANNEL})", self.version)
    }

    /// The updater's configuration for this copy: Khon Labs' signed stable feed, looked at
    /// [`FIRST_LOOK`] after Ore opens and every [`INTERVAL`], a newer Ore downloaded unasked and put
    /// in place as Ore quits, or at once on Restart to Update.
    pub fn config(&self) -> UpdaterConfig {
        let mut config = UpdaterConfig::new("Ore", &self.version)
            .with_channels(BuildChannel::Stable, CHANNEL)
            .with_trust(trust())
            .with_updates_dir(&self.updates);
        config.app_slug = APP.to_owned();
        config.bundle_id = BUNDLE_ID.to_owned();
        config.initial_delay = FIRST_LOOK;
        config.check_interval = INTERVAL;
        config.auto_check = true;
        config.install_on_quit = true;
        config
    }

    /// Where the updater keeps what it knows across launches: the update it downloaded, the
    /// newest release it has seen.
    fn store(&self) -> Arc<dyn UpdateStore> {
        Arc::new(FileUpdateStore::new(self.updates.join("updater.json")))
    }
}

/// What the updater trusts: a download signed with one of [`PUBLIC_KEYS`] and named by a release
/// no older than the last one seen. Ore isn't signed by Apple's or Windows' publisher checks yet,
/// so they don't add to it.
fn trust() -> TrustPolicy {
    TrustPolicy {
        ed25519_public_keys: PUBLIC_KEYS.to_vec(),
        signature_mode: SignatureMode::Required,
        enforce_monotonic_sequence: true,
        ..TrustPolicy::default()
    }
}

/// Keeps this copy current from Khon Labs' feed, as far as this system and copy allow: Rune's
/// updater, its work on a worker of its own. `quit` asks Ore to quit for Restart to Update, and
/// `waker` wakes the window when where the updates stand changes.
pub fn start(copy: &Copy, quit: QuitRequester, waker: Waker) -> UpdaterService {
    let config = copy.config();
    let store = copy.store();
    let make = platform::for_this_copy(config.clone(), Arc::clone(&store));
    UpdaterService::start(&config, make, Some(store), None, Some(quit), Some(waker))
}

/// Keeps a copy current through `make`'s platform instead, in memory: for the demo and tests.
pub fn start_with(copy: &Copy, make: MakePlatform, quit: QuitRequester, waker: Waker) -> UpdaterService {
    UpdaterService::start(&copy.config(), make, None, None, Some(quit), Some(waker))
}

/// Takes over this process when it was started to say which Ore it is, as the updater's helper or, on
/// Windows, as Ore's uninstaller, and exits once that is done; returns at once otherwise. First thing
/// in `main`, before any window: the updater asks an Ore it downloaded its version with no display and
/// while the older one runs, and turns the download away unless it answers and exits. `data` is where
/// Ore keeps the person's data, which an uninstall asked to purge removes.
pub fn run_if_asked(copy: &Copy, data: impl FnOnce() -> Option<PathBuf>) {
    if std::env::args_os().nth(1).is_some_and(|arg| arg == "--version") {
        println!("{}", copy.banner());
        std::process::exit(0);
    }
    platform::run_if_asked(copy, data);
}

#[cfg(test)]
mod tests;
