//! What Windows does for an update. Ore's installer puts `ore.exe` in a folder of the person's own
//! (`%LOCALAPPDATA%\Programs\Ore`), with its uninstaller and third-party notices beside it; an
//! update replaces that program, and the notices with it. Releases for Windows aren't signed yet,
//! so an update is trusted as far as the feed is: fetched over HTTPS, and only with the feed's
//! length and SHA-256 (`Download::check`). Windows' own `tar` unpacks the zip.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::{Source, staging};

/// What the feed's downloads and Ore's words call this kind of computer.
pub const COMPUTER: &str = "PC";

/// The program an update replaces, and the one an update brings.
const PROGRAM: &str = "ore.exe";

/// What Ore's installer leaves beside the program it installs.
const UNINSTALLER: &str = "unins000.exe";

/// What goes beside the program, which the installer puts there and each update brings again: the
/// third-party notices of the program it brings (scripts/release/notices.sh).
pub const BESIDE: &[&str] = &["ThirdPartyNotices.txt"];

/// The program this process runs from, when it runs as Ore's installer lays it out: `ore.exe` in
/// a folder named `Ore`. A program run by `cargo` has none. Only the path is looked at: whether the
/// installer put it there is [`why_held`]'s to find out, off the UI thread.
pub fn running_app() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let named = exe.file_name()?.to_string_lossy().eq_ignore_ascii_case(PROGRAM);
    let folder = exe.parent()?.file_name()?.to_string_lossy().eq_ignore_ascii_case("Ore");
    (named && folder).then_some(exe)
}

/// Why the running copy at `app` can't put an update in its own place, if it can't: Ore's
/// installer didn't put it there, or it can't change where it is.
pub fn why_held(app: &Path, _: &Source) -> Option<String> {
    let installed = app.parent().is_some_and(|folder| folder.join(UNINSTALLER).is_file());
    if !installed {
        return Some("it wasn’t installed with Ore’s installer".to_owned());
    }
    why_fixed(app)
}

/// Why this person can't put another program in `app`'s place, if they can't: it is in a folder
/// they can't change, as one installed for everyone is.
pub fn why_fixed(app: &Path) -> Option<String> {
    let Some(folder) = app.parent() else { return Some("it has no folder".to_owned()) };
    let probe = folder.join(format!(".ore-update-probe-{}", std::process::id()));
    match std::fs::write(&probe, b"") {
        Ok(()) => {
            std::fs::remove_file(&probe).ok();
            None
        }
        Err(_) => Some(format!("you can’t change {}; install Ore again, for you alone", folder.display())),
    }
}

/// The program an unpacked update holds.
pub fn the_app(unpacked: &Path) -> Result<PathBuf, String> {
    staging::the_exe(unpacked, PROGRAM)
}

/// Why the update just downloaded won't go in, if it won't. Unsigned, it has nothing to show
/// beyond the feed's length and digest, which it already matched.
pub fn check(_: &Path, _: &Path, _: &Source, _: &str) -> Result<(), String> {
    Ok(())
}

/// Why the update checked won't go in now, if it won't: nothing more to ask of it than at first.
pub fn recheck(_: &Path, _: &Path, _: &Source) -> Result<(), String> {
    Ok(())
}

/// Unpacks the zip at `archive` into `into` with Windows' own `tar`, by its full path.
pub fn unpack(archive: &Path, into: &Path) -> Result<(), String> {
    let root = std::env::var_os("SystemRoot").ok_or("Windows doesn’t say where it is")?;
    let tar = PathBuf::from(root).join("System32").join("tar.exe");
    let output = Command::new(tar)
        .arg("-xf")
        .arg(archive)
        .arg("-C")
        .arg(into)
        .output()
        .map_err(|err| format!("couldn’t unpack the update ({err})"))?;
    if output.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&output.stderr);
    Err(format!("couldn’t unpack the update ({})", said.trim()))
}

/// Copies the program at `from` to `to`.
pub fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::copy(from, to).map(|_| ())
}
