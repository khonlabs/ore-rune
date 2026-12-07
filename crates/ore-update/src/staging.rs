//! Putting an app in another's place on disk: the one app an unpacked archive holds, and the swap
//! that moves the running copy aside, moves the update in where it was and, should that fail,
//! moves the running copy back, so there is always a whole app at its path.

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

/// Puts `staged` where `dest` is: `dest` moves aside beside itself, `staged` moves in, and what
/// was `dest` is deleted. Should `staged` not go in, `dest` goes back. `copy` moves `staged` when
/// a rename can't, from another volume.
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
    move_dir(staged, &incoming, &copy).map_err(|err| format!("couldn’t put the update beside Ore: {err}"))?;
    if let Err(err) = std::fs::rename(dest, &outgoing) {
        std::fs::remove_dir_all(&incoming).ok();
        return Err(format!("couldn’t move this copy of Ore aside: {err}"));
    }
    if let Err(err) = std::fs::rename(&incoming, dest) {
        // Back where it was, or the app is gone from its folder.
        let back = std::fs::rename(&outgoing, dest);
        std::fs::remove_dir_all(&incoming).ok();
        return Err(match back {
            Ok(()) => format!("couldn’t put the update in Ore’s place: {err}"),
            Err(lost) => format!(
                "couldn’t put the update in Ore’s place ({err}), nor this copy back ({lost}): it is at {}",
                outgoing.display()
            ),
        });
    }
    // The running copy goes on from memory; its files are no longer needed.
    std::fs::remove_dir_all(&outgoing).ok();
    Ok(())
}

/// Renames `from` to `to`, or copies it with `copy` and removes it where they are on different
/// volumes.
fn move_dir(from: &Path, to: &Path, copy: &impl Fn(&Path, &Path) -> io::Result<()>) -> io::Result<()> {
    match std::fs::rename(from, to) {
        Err(err) if err.kind() == io::ErrorKind::CrossesDevices => {
            if let Err(err) = copy(from, to) {
                std::fs::remove_dir_all(to).ok();
                return Err(err);
            }
            std::fs::remove_dir_all(from).ok();
            Ok(())
        }
        moved => moved,
    }
}

#[cfg(test)]
mod tests;
