//! Ore on Windows: installed for the person alone in `%LOCALAPPDATA%\Programs\Ore` by Rune's own
//! per-user installer, which is Ore itself (`setup.exe` is `ore.exe` carrying the release, and
//! `ore.exe --uninstall` takes it out), and kept current by swapping that whole folder for the
//! newer release's.
//!
//! Two things are Ore's own, beside what the installer registers:
//! - **A copy Inno Setup installed**, as Ore's installer was before, is taken over as it first
//!   runs the updater: registered as the installer registers it, Inno's uninstaller and its entry
//!   in Settings › Apps removed, since the first update's swap would leave that entry pointing at
//!   an uninstaller gone with the folder.
//! - **Ore as a mail app** Windows offers in Settings › Apps › Default apps: email links open Ore,
//!   which Rune hands to `App::open_url`. Registered while Ore runs from its install, so a fresh
//!   install and an update alike keep it, and removed as Ore uninstalls.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use rune_core::win_reg::CURRENT_USER;
use rune_update::apply::ApplyHostConfig;
use rune_update::config::UpdaterConfig;
use rune_update::feed::Feed;
use rune_update::hooks::DefaultHooks;
use rune_update::platform::Platform;
use rune_update::store::UpdateStore;
use rune_update::transport::Transport;
use rune_update::win_install::{self, Identity, ProductSpec, UNINSTALL_KEY};
use rune_update::windows::supervisor::SupervisorConfig;
use rune_update::windows::{WindowsOptions, WindowsPlatform};

use crate::{APP, ARTIFACT, CHANNEL, Copy};

/// The program, at the top of the install folder and of each release's zip.
const EXE: &str = "ore.exe";

/// Inno Setup's entry for Ore among installed programs: its `AppId`, as Inno Setup keys it.
const INNO_ENTRY: &str = "{ACF9B1AC-526F-456D-927F-9DE3E259AC88}_is1";

/// What Inno Setup left beside `ore.exe`: its uninstaller and the record it uninstalls from.
const INNO_FILES: [&str; 2] = ["unins000.exe", "unins000.dat"];

/// Ore's email links: the class they open, and where Windows' Default apps finds Ore's offer.
const MAILTO_CLASS: &str = r"Software\Classes\Ore.mailto";
const CAPABILITIES: &str = r"Software\Khon Labs\Ore\Capabilities";
const REGISTERED_APPLICATIONS: &str = r"Software\RegisteredApplications";

/// Ore as Rune's installer knows it: its entry among installed programs and its notifications'
/// identity are both Ore's bundle identifier; no URL scheme of its own (`mailto:` is registered
/// as Windows' Default apps expects, [`register_mail_app`]).
fn product(copy: &Copy) -> ProductSpec {
    ProductSpec::new("Ore", &copy.bundle_id, EXE, &copy.version)
        .with_app_artifact(APP, ARTIFACT)
        .with_channels(CHANNEL, CHANNEL)
        .with_publisher("Khon Labs")
        .with_homepage("https://khonlabs.com/ore")
        .with_scheme("")
        .with_family("", vec![INNO_ENTRY.to_owned()])
}

/// Settles the install `exe` runs from, before the updater looks at it: a copy Inno Setup
/// installed is taken over, and an installed Ore is offered as a mail app. Whether or not this
/// build keeps itself current.
pub(crate) fn settle(exe: &Path, config: &UpdaterConfig) {
    let Some(root) = exe.parent() else { return };
    let spec = product(&copy_of(config));
    if let Err(why) = adopt_inno_install(&spec, root) {
        eprintln!("updater: couldn't take over the install Inno Setup made: {why}");
    }
    if win_install::settle_identity(&spec, root) == Identity::Installed
        && let Err(why) = register_mail_app(&root.join(EXE))
    {
        eprintln!("updater: couldn't register Ore as a mail app: {why}");
    }
}

/// The folder Ore's installer put it in, kept current; none when this copy wasn't installed (run
/// from where it was unpacked, say), and the updater says so.
pub(crate) fn platform(
    exe: &Path,
    config: UpdaterConfig,
    feed: Arc<dyn Feed>,
    transport: Arc<dyn Transport>,
    store: Arc<dyn UpdateStore>,
) -> Option<Arc<dyn Platform>> {
    let options = WindowsOptions { product: Some(product(&copy_of(&config))), ..WindowsOptions::default() };
    let windows =
        WindowsPlatform::build(exe, config, feed, transport, Some(store), Some(Arc::new(DefaultHooks)), options)?;
    Some(windows)
}

/// The copy `config` was made for.
fn copy_of(config: &UpdaterConfig) -> Copy {
    Copy {
        bundle_id: config.bundle_id.clone(),
        version: config.current_version.clone(),
        updates: config.updates_dir.clone().unwrap_or_default(),
    }
}

/// The helper's configuration: after an update's swap it refreshes Ore's entry among installed
/// programs; an uninstall first takes Ore out of the mail apps Windows offers.
pub(crate) fn host<D: FnOnce() -> Option<PathBuf>>(copy: &Copy, host: ApplyHostConfig<D>) -> ApplyHostConfig<D> {
    if std::env::args_os().nth(1).is_some_and(|arg| arg == "--uninstall") {
        unregister_mail_app();
    }
    let spec = product(copy);
    host.with_windows(move || SupervisorConfig { product: Some(spec), ..SupervisorConfig::default() })
}

/// Takes over a copy Inno Setup installed at `root`: registers it as Rune's installer does,
/// keeping a Desktop shortcut the person had, then removes Inno's entry and uninstaller. Nothing
/// when Inno Setup didn't install the copy at `root`.
fn adopt_inno_install(spec: &ProductSpec, root: &Path) -> Result<(), String> {
    let entry = format!(r"{UNINSTALL_KEY}\{INNO_ENTRY}");
    let Ok(inno) = CURRENT_USER.open_read(&entry) else { return Ok(()) };
    let location = inno.get_string("InstallLocation").map_err(|e| format!("{e:?}"))?;
    if !win_install::same_path(Path::new(location.trim_end_matches('\\')), root) {
        return Ok(());
    }
    let desktop_shortcut = desktop_shortcut_exists(spec);
    win_install::register(spec, root, desktop_shortcut)?;
    CURRENT_USER.delete_tree(&entry).map_err(|e| format!("{e:?}"))?;
    for file in INNO_FILES {
        match std::fs::remove_file(root.join(file)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(format!("{file}: {e}")),
            _ => {}
        }
    }
    Ok(())
}

/// Whether the person has Ore's shortcut on their Desktop, as Inno Setup offered to make it.
fn desktop_shortcut_exists(spec: &ProductSpec) -> bool {
    let (Some(profile), Ok(link)) = (std::env::var_os("USERPROFILE"), spec.shortcut_file_name()) else {
        return false;
    };
    PathBuf::from(profile).join("Desktop").join(link).is_file()
}

/// Offers Ore among the mail apps in Windows' Default apps, opening email links with `exe`.
fn register_mail_app(exe: &Path) -> Result<(), String> {
    let exe = exe.display();
    let set = |key: &str, name: &str, value: &str| {
        CURRENT_USER.create(key).and_then(|key| key.set_string(name, value)).map_err(|e| format!("{key}: {e:?}"))
    };
    set(MAILTO_CLASS, "", "Email Link")?;
    set(MAILTO_CLASS, "URL Protocol", "")?;
    set(&format!(r"{MAILTO_CLASS}\DefaultIcon"), "", &format!("{exe},0"))?;
    set(&format!(r"{MAILTO_CLASS}\shell\open\command"), "", &format!("\"{exe}\" \"%1\""))?;
    set(CAPABILITIES, "ApplicationName", "Ore")?;
    set(CAPABILITIES, "ApplicationDescription", "Mail and calendar, kept on this PC")?;
    set(&format!(r"{CAPABILITIES}\URLAssociations"), "mailto", "Ore.mailto")?;
    set(REGISTERED_APPLICATIONS, "Ore", CAPABILITIES)
}

/// Takes Ore out of the mail apps Windows offers. What is already gone stays gone.
fn unregister_mail_app() {
    if let Ok(apps) = CURRENT_USER.open_write(REGISTERED_APPLICATIONS) {
        apps.delete_value("Ore").ok();
    }
    CURRENT_USER.delete_tree(MAILTO_CLASS).ok();
    CURRENT_USER.delete_tree(r"Software\Khon Labs\Ore").ok();
}
