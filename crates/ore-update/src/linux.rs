//! What Linux does for an update. Ore for Linux is an AppImage: one file the person keeps where they
//! like, which the AppImage runtime mounts to run Ore from, telling it the file in `APPIMAGE` and
//! the mount in `APPDIR`. An update replaces that file, and the feed's download is the AppImage
//! itself. Releases for Linux aren't signed, so an update is trusted as far as the feed is: fetched
//! over HTTPS, and only with the feed's length and SHA-256 (`Download::check`).
//!
//! Rune starts an app again (`Tx::relaunch`) from the program this process runs, which here is
//! inside the mount, the old Ore's, that goes when Ore does: [`reopen`] opens the AppImage instead,
//! once this process has gone.

use std::ffi::OsString;
use std::io::{self, Read};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::{Source, staging};

/// What the feed's downloads and Ore's words call this kind of computer.
pub const COMPUTER: &str = "computer";

/// The AppImage an unpacked update holds.
const PROGRAM: &str = "Ore.AppImage";

/// What goes beside the AppImage: nothing, as all it needs is inside it, its third-party notices too.
pub const BESIDE: &[&str] = &[];

/// What starts an AppImage of the second type: an ELF program (`\x7fELF`) marked `AI` 2 where the
/// ELF header leaves room.
const MAGIC: [(usize, &[u8]); 2] = [(0, b"\x7fELF"), (8, b"AI\x02")];

/// How a shell of the system's opens the AppImage `$2` once the process `$1` has gone (no longer in
/// `/proc`, or only a zombie its parent hasn't reaped), waiting for it ten seconds at most, as
/// Rune's relaunch does.
const REOPEN: &str = r#"i=0
while [ "$i" -lt 100 ] && read -r stat 2>/dev/null <"/proc/$1/stat"; do
  state=${stat##*) }
  [ "${state%% *}" = Z ] && break
  i=$((i + 1))
  sleep 0.1
done
exec "$2""#;

/// The AppImage this process runs from, when it runs from one. A program run by `cargo` has none.
/// Only the path is looked at: whether the file is there is [`why_held`]'s to find out, off the UI
/// thread.
pub fn running_app() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    appimage(std::env::var_os("APPIMAGE"), std::env::var_os("APPDIR"), &exe)
}

/// The AppImage `appimage` names, when `exe` runs from inside its mount at `appdir`: the runtime
/// set both for this process, rather than an Ore started from another AppImage being passed them.
fn appimage(appimage: Option<OsString>, appdir: Option<OsString>, exe: &Path) -> Option<PathBuf> {
    let (appimage, appdir) = (PathBuf::from(appimage?), PathBuf::from(appdir?));
    let inside = appdir.is_absolute() && exe.starts_with(&appdir) && exe != appdir;
    (inside && appimage.is_absolute()).then_some(appimage)
}

/// Why the running copy at `app` can't put an update in its own place, if it can't: it isn't an
/// AppImage on this computer's disk, or it can't change where it is ([`why_fixed`]).
pub fn why_held(app: &Path, _: &Source) -> Option<String> {
    if !app.is_file() {
        return Some(format!("{} isn’t a file on this computer", app.display()));
    }
    why_fixed(app)
}

/// Why this person can't put another AppImage in `app`'s place, if they can't: it is in a folder
/// they can't change, as one kept for everyone is.
pub fn why_fixed(app: &Path) -> Option<String> {
    let Some(folder) = app.parent() else { return Some("it has no folder".to_owned()) };
    (!staging::can_change(folder))
        .then(|| format!("you can’t change {}; keep Ore’s AppImage in a folder of your own", folder.display()))
}

/// The AppImage an unpacked update holds.
pub fn the_app(unpacked: &Path) -> Result<PathBuf, String> {
    staging::the_exe(unpacked, PROGRAM)
}

/// Why the update just downloaded won't go in, if it won't: it isn't an AppImage. Unsigned, it has
/// nothing more to show beyond the feed's length and digest, which it already matched.
pub fn check(app: &Path, _: &Path, _: &Source, _: &str) -> Result<(), String> {
    appimage_file(app)
}

/// Why the update checked won't go in now, if it won't: it is no longer an AppImage.
pub fn recheck(app: &Path, _: &Path, _: &Source) -> Result<(), String> {
    appimage_file(app)
}

/// Whether the file at `app` starts as an AppImage does.
fn appimage_file(app: &Path) -> Result<(), String> {
    let mut head = [0; 11];
    std::fs::File::open(app)
        .and_then(|mut file| file.read_exact(&mut head))
        .map_err(|err| format!("couldn’t read the update: {err}"))?;
    let marked = MAGIC.iter().all(|&(at, mark)| head.get(at..at + mark.len()) == Some(mark));
    if marked { Ok(()) } else { Err("the update isn’t an AppImage".to_owned()) }
}

/// Puts the AppImage downloaded to `archive` in `into` as one the person may run: the feed's
/// download is the AppImage itself, with nothing to unpack.
pub fn unpack(archive: &Path, into: &Path) -> Result<(), String> {
    let program = into.join(PROGRAM);
    std::fs::rename(archive, &program).map_err(|err| format!("couldn’t keep the update: {err}"))?;
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755))
        .map_err(|err| format!("couldn’t make the update one to run: {err}"))
}

/// Copies the AppImage at `from` to `to`, as one to run.
pub fn copy(from: &Path, to: &Path) -> io::Result<()> {
    std::fs::copy(from, to).map(|_| ())
}

/// Opens the AppImage at `app` once this process has gone ([`REOPEN`]): from a shell of the
/// system's, outside the mount that goes with this Ore, without what this one's runtime told it.
pub fn reopen(app: &Path) -> io::Result<()> {
    Command::new("/bin/sh")
        .args(["-c", REOPEN, "ore-reopen"])
        .arg(std::process::id().to_string())
        .arg(app)
        .env_remove("APPIMAGE")
        .env_remove("APPDIR")
        .env_remove("ARGV0")
        .env_remove("OWD")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(drop)
}

#[cfg(test)]
mod tests;
