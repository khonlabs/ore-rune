//! Putting an app in another's place on disk: the one app an unpacked archive holds (a Mac's
//! `Ore.app` folder, Windows' `ore.exe`), and the swap that moves the running copy aside, moves the
//! update in where it was and, should that fail, moves the running copy back, so there is always a
//! whole app at its path. Windows keeps a running program's file until it exits, so what a swap
//! moved aside there is cleared by the next launch's [`sweep`]. What goes beside a program follows
//! it ([`put_beside`]).

use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Tells apart the names one process gives what it moves beside an app.
static SWAPS: AtomicU64 = AtomicU64::new(0);

/// The one app `unpacked` holds: a folder named `*.app`, not a link to one.
pub fn the_app(unpacked: &Path) -> Result<PathBuf, String> {
    let entries = std::fs::read_dir(unpacked).map_err(|err| format!("couldn’t read the unpacked update: {err}"))?;
    let mut apps: Vec<PathBuf> = entries
        .flatten()
        // `file_type` doesn't follow links: a link to an app elsewhere is no app here.
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "app"))
        .collect();
    match apps.len() {
        1 => Ok(apps.remove(0)),
        found => Err(format!("the update holds {found} apps, not one")),
    }
}

/// The one program `unpacked` holds: a file named `name` (in any case), not a link to one.
pub fn the_exe(unpacked: &Path, name: &str) -> Result<PathBuf, String> {
    let entries = std::fs::read_dir(unpacked).map_err(|err| format!("couldn’t read the unpacked update: {err}"))?;
    let mut found: Vec<PathBuf> = entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .filter(|entry| entry.file_name().to_string_lossy().eq_ignore_ascii_case(name))
        .map(|entry| entry.path())
        .collect();
    match found.len() {
        1 => Ok(found.remove(0)),
        0 => Err(format!("the update holds no {name}")),
        more => Err(format!("the update holds {more} copies of {name}")),
    }
}

/// Puts `staged` where `dest` is: `dest` moves aside beside itself, `staged` moves in, and what
/// was `dest` is deleted, or left for [`sweep`] where the system holds it. Should `staged` not go
/// in, `dest` goes back. Each is an app's folder or a program's file. `copy` moves `staged` when a
/// rename can't, from another volume.
pub fn swap(staged: &Path, dest: &Path, copy: impl Fn(&Path, &Path) -> io::Result<()>) -> Result<(), String> {
    let parent = dest.parent().ok_or("the app has no folder")?;
    let name = dest.file_name().ok_or("the app has no name")?.to_string_lossy().into_owned();
    let mark = format!("{}-{}", std::process::id(), SWAPS.fetch_add(1, Ordering::Relaxed));
    let incoming = parent.join(format!(".{name}.update-{mark}"));
    let outgoing = parent.join(format!(".{name}.previous-{mark}"));
    for path in [&incoming, &outgoing] {
        if std::fs::symlink_metadata(path).is_ok() {
            return Err(format!("something is already at {}", path.display()));
        }
    }
    // Beside the app first, so the two renames that follow stay on its volume.
    move_item(staged, &incoming, &copy).map_err(|err| format!("couldn’t put the update beside Ore: {err}"))?;
    if let Err(err) = std::fs::rename(dest, &outgoing) {
        remove(&incoming).ok();
        return Err(format!("couldn’t move this copy of Ore aside: {err}"));
    }
    if let Err(err) = std::fs::rename(&incoming, dest) {
        // Back where it was, or the app is gone from its folder.
        let back = std::fs::rename(&outgoing, dest);
        remove(&incoming).ok();
        return Err(match back {
            Ok(()) => format!("couldn’t put the update in Ore’s place: {err}"),
            Err(lost) => format!(
                "couldn’t put the update in Ore’s place ({err}), nor this copy back ({lost}): it is at {}",
                outgoing.display()
            ),
        });
    }
    // The running copy goes on from memory; its files are no longer needed. Windows keeps a
    // running program's file: the next launch's sweep clears it.
    remove(&outgoing).ok();
    Ok(())
}

/// Puts the file `name` the update unpacked in `unpacked` holds beside the app at `dest`, in place
/// of the one there: what goes with a program, such as its third-party notices. An update without
/// it leaves the one there.
pub fn put_beside(unpacked: &Path, name: &str, dest: &Path) -> Result<(), String> {
    let brought = unpacked.join(name);
    // `symlink_metadata` doesn't follow links: a link to a file elsewhere is no file here.
    if !std::fs::symlink_metadata(&brought).is_ok_and(|kind| kind.is_file()) {
        return Ok(());
    }
    let folder = dest.parent().ok_or("the app has no folder")?;
    std::fs::copy(&brought, folder.join(name)).map_err(|err| format!("couldn’t put {name} beside Ore: {err}"))?;
    Ok(())
}

/// Whether this person can change `folder`: put a file in it and take it away, as a swap does.
pub fn can_change(folder: &Path) -> bool {
    let probe = folder.join(format!(".ore-update-probe-{}", std::process::id()));
    match std::fs::write(&probe, b"") {
        Ok(()) => {
            std::fs::remove_file(&probe).ok();
            true
        }
        Err(_) => false,
    }
}

/// Clears what swaps left beside `dest`:a copy moved aside that the system still held, or an
/// update moved in by a swap cut short. Errors are left: the next sweep tries again.
pub fn sweep(dest: &Path) {
    let (Some(parent), Some(name)) = (dest.parent(), dest.file_name()) else { return };
    let name = name.to_string_lossy();
    let (previous, update) = (format!(".{name}.previous-"), format!(".{name}.update-"));
    let Ok(entries) = std::fs::read_dir(parent) else { return };
    for entry in entries.flatten() {
        let left = entry.file_name().to_string_lossy().into_owned();
        if left.starts_with(&previous) || left.starts_with(&update) {
            remove(&entry.path()).ok();
        }
    }
}

/// Renames `from` to `to`, or copies it with `copy` and removes it where they are on different
/// volumes.
fn move_item(from: &Path, to: &Path, copy: &impl Fn(&Path, &Path) -> io::Result<()>) -> io::Result<()> {
    match std::fs::rename(from, to) {
        Err(err) if err.kind() == io::ErrorKind::CrossesDevices => {
            if let Err(err) = copy(from, to) {
                remove(to).ok();
                return Err(err);
            }
            remove(from).ok();
            Ok(())
        }
        moved => moved,
    }
}

/// Deletes the folder or file at `path`; a link goes, not what it points to.
fn remove(path: &Path) -> io::Result<()> {
    if std::fs::symlink_metadata(path)?.is_dir() { std::fs::remove_dir_all(path) } else { std::fs::remove_file(path) }
}

#[cfg(test)]
mod tests;
