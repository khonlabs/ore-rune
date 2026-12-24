use std::path::PathBuf;
use std::time::Duration;

use rune_update::feed::allowed_update_url;
use rune_update::trust::{MacTeamPolicy, SignatureMode, WindowsPublisherPolicy};

use super::{CHANNEL, Copy, FEED, PUBLIC_KEYS, trust};

fn copy() -> Copy {
    Copy { version: "0.4.2".to_owned(), updates: PathBuf::from("/tmp/ore-updates") }
}

#[test]
fn a_copy_follows_khon_labs_stable_channel_as_ore() {
    let config = copy().config();
    assert_eq!(config.app_name, "Ore");
    assert_eq!(config.app_slug, "ore");
    assert_eq!(config.bundle_id, "com.khonlabs.ore");
    assert_eq!(config.current_version, "0.4.2");
    assert_eq!(config.feed_channel, CHANNEL);
    assert_eq!(config.updates_dir.as_deref(), Some(PathBuf::from("/tmp/ore-updates").as_path()));
    assert!(config.validate().is_ok());
}

#[test]
fn ore_looks_soon_after_it_opens_then_hourly_and_installs_as_it_quits() {
    let config = copy().config();
    assert_eq!(config.initial_delay, Duration::from_secs(10));
    assert_eq!(config.check_interval, Duration::from_secs(3600));
    assert!(config.auto_check);
    assert!(config.install_on_quit);
    assert!(!config.auto_install_on_ready, "a newer Ore waits for the person or for Ore to quit");
}

#[test]
fn a_copy_says_which_ore_it_is_as_the_updater_that_downloaded_it_expects() {
    let config = copy().config();
    assert_eq!(copy().banner(), "ore 0.4.2 (stable)");
    assert_eq!(copy().banner(), format!("{} 0.4.2 ({})", config.app_slug, config.build_channel.as_str()));
}

#[test]
fn only_a_signed_feed_that_never_goes_back_is_trusted() {
    let trust = trust();
    assert_eq!(trust.signature_mode, SignatureMode::Required);
    assert!(trust.enforce_monotonic_sequence);
    assert_eq!(trust.ed25519_public_keys, PUBLIC_KEYS);
    // Ore isn't signed by Apple's or Microsoft's publisher checks yet.
    assert_eq!(trust.mac_team, MacTeamPolicy::Disabled);
    assert_eq!(trust.windows_publisher, WindowsPublisherPolicy::Disabled);
}

#[test]
fn every_copy_holds_khon_labs_release_key() {
    assert!(!PUBLIC_KEYS.is_empty(), "without a key no copy of Ore takes an update");
    assert!(PUBLIC_KEYS.iter().all(|key| key.iter().any(|&byte| byte != 0)));
}

#[test]
fn the_feed_is_one_the_updater_reads() {
    assert!(allowed_update_url(FEED), "{FEED} is HTTPS on a public host");
}
