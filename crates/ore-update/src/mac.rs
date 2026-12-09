//! What a Mac does for an update, through its own tools: `codesign` and `spctl` say whose app it
//! is and whether Apple notarized it, `ditto` unpacks an archive and copies an app with its
//! signature whole, and `plutil` reads an app's version. The app replaced is the `Ore.app` folder.
//!
//! How far an update is trusted follows the copy it replaces. A copy that is Khon Labs' signed Ore
//! takes only Khon Labs' notarized Ore, so it never goes back to an unsigned one. A copy released
//! unsigned, as Ore is for now, takes one trusted as far as the feed (HTTPS, and the feed's length
//! and SHA-256) whose signature, ad hoc or not, holds over every file, and that is Ore.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::{Source, staging};

/// What the feed's downloads and Ore's words call this kind of computer.
pub const COMPUTER: &str = "Mac";

/// What goes beside the app: nothing, as all it needs is inside it, its third-party notices too.
pub const BESIDE: &[&str] = &[];

/// The app this process runs from, when it runs from one: `…/Ore.app` for
/// `…/Ore.app/Contents/MacOS/ore`. A program run by `cargo` has none.
pub fn running_app() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let app = contents.parent()?;
    let bundled = macos.file_name()? == "MacOS"
        && contents.file_name()? == "Contents"
        && app.extension().is_some_and(|extension| extension == "app");
    bundled.then(|| app.to_path_buf())
}

/// Why the running copy at `app` can't put an update in its own place, if it can't: it can't
/// change where it is ([`why_fixed`]).
pub fn why_held(app: &Path, _: &Source) -> Option<String> {
    why_fixed(app)
}

/// The app an unpacked update holds.
pub fn the_app(unpacked: &Path) -> Result<PathBuf, String> {
    staging::the_app(unpacked)
}

/// Why the update just downloaded at `app` won't go in place of the copy `running`, if it won't:
/// it must be Ore at `version` and, where `running` is Khon Labs' signed Ore, Khon Labs' notarized
/// Ore, which Gatekeeper accepts.
pub fn check(app: &Path, running: &Path, source: &Source, version: &str) -> Result<(), String> {
    let trusted = if signed(running, source) {
        verify(app, &source.bundle_id, &source.team, true)
    } else {
        intact(app, &source.bundle_id)
    };
    trusted.map_err(|why| format!("the update was turned away: {why}"))?;
    let says = version_of(app)?;
    if says != version {
        return Err(format!("the update says it is Ore {says}, not {version}"));
    }
    Ok(())
}

/// Why the update checked at `app` won't go in place of the copy `running` now, if it won't: it
/// changed since.
pub fn recheck(app: &Path, running: &Path, source: &Source) -> Result<(), String> {
    let trusted = if signed(running, source) {
        verify(app, &source.bundle_id, &source.team, false)
    } else {
        intact(app, &source.bundle_id)
    };
    trusted.map_err(|why| format!("the downloaded update changed since it was checked: {why}"))
}

/// Whether the copy at `app` is Khon Labs' signed Ore, which takes only signed updates.
fn signed(app: &Path, source: &Source) -> bool {
    verify(app, &source.bundle_id, &source.team, false).is_ok()
}

/// Why `app` isn't Ore, whole, if it isn't: its signature, ad hoc or not, holds over every file,
/// and it is `bundle_id`.
fn intact(app: &Path, bundle_id: &str) -> Result<(), String> {
    run(Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(format!("-R=identifier \"{bundle_id}\""))
        .arg(app))
    .map_err(|why| format!("it isn’t Ore, whole ({why})"))
}

/// Why this person can't put another app in `app`'s place, if they can't: an app macOS runs from
/// a hidden copy (one opened where it was downloaded, never moved), or in a folder they can't
/// change.
pub fn why_fixed(app: &Path) -> Option<String> {
    if app.components().any(|part| part.as_os_str() == "AppTranslocation") {
        return Some("it runs from where it was downloaded; move it to Applications".to_owned());
    }
    let Some(folder) = app.parent() else { return Some("it has no folder".to_owned()) };
    let probe = folder.join(format!(".ore-update-probe-{}", std::process::id()));
    match std::fs::write(&probe, b"") {
        Ok(()) => {
            std::fs::remove_file(&probe).ok();
            None
        }
        Err(_) => Some(format!("you can’t change {}", folder.display())),
    }
}

/// The code requirement an update meets: Apple's anchor, `bundle_id`, a Developer ID certificate
/// of `team` and, where `notarized`, Apple's notarization.
fn requirement(bundle_id: &str, team: &str, notarized: bool) -> String {
    let signed = format!(
        "anchor apple generic and identifier \"{bundle_id}\" \
         and certificate 1[field.1.2.840.113635.100.6.2.6] exists \
         and certificate leaf[field.1.2.840.113635.100.6.1.13] exists \
         and certificate leaf[subject.OU] = \"{team}\""
    );
    if notarized { format!("{signed} and notarized") } else { signed }
}

/// Why `app` isn't `bundle_id` signed by `team`'s Developer ID, whole, if it isn't. `gatekeeper`
/// also asks for Apple's notarization and has Gatekeeper assess it, which may go online: for an
/// update just downloaded, not for one checked already.
fn verify(app: &Path, bundle_id: &str, team: &str, gatekeeper: bool) -> Result<(), String> {
    let signed = run(Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(format!("-R={}", requirement(bundle_id, team, gatekeeper)))
        .arg(app));
    signed.map_err(|why| format!("it isn’t Khon Labs’ signed Ore ({why})"))?;
    if gatekeeper {
        run(Command::new("/usr/sbin/spctl").args(["--assess", "--type", "execute"]).arg(app))
            .map_err(|why| format!("Gatekeeper turned it away ({why})"))?;
    }
    Ok(())
}

/// The version `app` says it is.
fn version_of(app: &Path) -> Result<String, String> {
    let plist = app.join("Contents/Info.plist");
    let said = Command::new("/usr/bin/plutil")
        .args(["-extract", "CFBundleShortVersionString", "raw", "-o", "-"])
        .arg(&plist)
        .output()
        .map_err(|err| format!("couldn’t read its version: {err}"))?;
    if !said.status.success() {
        return Err("it says no version".to_owned());
    }
    Ok(String::from_utf8_lossy(&said.stdout).trim().to_owned())
}

/// Unpacks the zip at `archive` into `into`.
pub fn unpack(archive: &Path, into: &Path) -> Result<(), String> {
    run(Command::new("/usr/bin/ditto").args(["-x", "-k"]).arg(archive).arg(into))
        .map_err(|why| format!("couldn’t unpack the update ({why})"))
}

/// Copies the app at `from` to `to`, its signature, links and attributes whole.
pub fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
    run(Command::new("/usr/bin/ditto").arg(from).arg(to)).map_err(std::io::Error::other)
}

/// Runs `command`, saying what it said when it fails.
fn run(command: &mut Command) -> Result<(), String> {
    let output = command.output().map_err(|err| err.to_string())?;
    if output.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&output.stderr);
    let said = said.trim();
    Err(if said.is_empty() { format!("exited with {}", output.status) } else { said.to_owned() })
}
